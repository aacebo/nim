use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use candle_core::{DType, Device, Tensor, quantized::gguf_file};
use candle_nn::VarBuilder;
use candle_transformers::models::qwen3::Config;
use candle_transformers::models::{quantized_qwen3, qwen3};
use candle_transformers::utils::apply_repeat_penalty;
use nim_chat::{
    Chat, ChatAgentMessage, ChatMessage, ChatMessageContent, ChatMessageContentPart, ChatUserMessage, Format, Parser, Response,
    StopReason, Usage, format::chatml::ChatML,
};

use nim_ai::{Complete, Model, Summarize, SummarizeOptions, TextOutput};

use crate::qwen::{Presence, QwenSampler};

use super::{repetition, tool_constraint::ToolConstraint};

const MIN_THINKING_TOKENS: usize = 16;
const ANSWER_RESERVE: usize = 1024;
const DEFAULT_OUTPUT_TOKENS: usize = 32768;

pub struct Qwen3Generator {
    model: Mutex<Qwen3Runtime>,
    context_limit: usize,
}

struct Generation {
    result: nim_error::Result<Option<ChatAgentMessage>>,
    stop_reason: Option<StopReason>,
    usage: Usage,
    invalid_tool: bool,
    repeated_answer: bool,
}

enum Qwen3Runtime {
    Safetensors(qwen3::ModelForCausalLM),
    Quantized(quantized_qwen3::ModelWeights),
}

impl Qwen3Runtime {
    fn clear_kv_cache(&mut self) {
        match self {
            Self::Safetensors(model) => model.clear_kv_cache(),
            Self::Quantized(model) => model.clear_kv_cache(),
        }
    }

    fn forward(&mut self, input: &Tensor, offset: usize, chunk_size: usize) -> nim_error::Result<Tensor> {
        let logits = crate::qwen::forward_with_chunk(input, offset, chunk_size, |input, offset| {
            Ok(match self {
                Self::Safetensors(model) => model.forward(input, offset)?,
                Self::Quantized(model) => model.forward(input, offset)?,
            })
        })?;

        Ok(logits.flatten_all()?.to_dtype(DType::F32)?)
    }
}

impl Qwen3Generator {
    pub fn new(config: &Config, vars: VarBuilder) -> nim_error::Result<Self> {
        Ok(Self {
            model: Mutex::new(Qwen3Runtime::Safetensors(qwen3::ModelForCausalLM::new(config, vars)?)),
            context_limit: config.max_position_embeddings,
        })
    }

    pub fn quantized(config: &Config, path: impl AsRef<Path>, device: &Device) -> nim_error::Result<Self> {
        let mut file = std::fs::File::open(path)?;
        let content = gguf_file::Content::read(&mut file)?;
        let context_limit = content
            .metadata
            .get("qwen3.context_length")
            .ok_or_else(|| nim_error::Diagnostic::message("GGUF is missing qwen3.context_length"))?
            .to_u32()? as usize;
        let model = quantized_qwen3::ModelWeights::from_gguf(content, &mut file, device)?;

        Ok(Self {
            model: Mutex::new(Qwen3Runtime::Quantized(model)),
            context_limit: config.max_position_embeddings.min(context_limit),
        })
    }

    fn one(
        &self,
        model: &Model,
        mut chat: Chat,
        mut emit: Option<&mut dyn FnMut(nim_chat::ChatMessageContentEvent) -> nim_error::Result<()>>,
    ) -> nim_error::Result<Response<ChatAgentMessage>> {
        let mut usage = Usage {
            input_tokens: 0,
            output_tokens: 0,
            total_tokens: 0,
            tokens_per_second: 0.0,
        };
        let mut generation_seconds = 0.0;
        let mut retried_thinking = false;
        let mut retried_tool = false;
        let mut retried_memory = false;
        let mut retried_repetition = false;
        let mut prefill_chunk = 512;

        loop {
            let Generation {
                result,
                stop_reason,
                usage: attempt_usage,
                invalid_tool,
                repeated_answer,
            } = self.generate(model, &chat, &mut emit, prefill_chunk).map_err(|error| {
                nim_error::Diagnostic::message(format!(
                    "Qwen3 generation failed before stopping (input tokens: {}, output tokens: {}): {error}",
                    usage.input_tokens, usage.output_tokens
                ))
            })?;

            if attempt_usage.tokens_per_second > 0.0 {
                generation_seconds += attempt_usage.output_tokens as f64 / attempt_usage.tokens_per_second;
            }

            usage.input_tokens += attempt_usage.input_tokens;
            usage.output_tokens += attempt_usage.output_tokens;
            usage.total_tokens = usage.input_tokens + usage.output_tokens;
            usage.tokens_per_second = if generation_seconds > 0.0 {
                usage.output_tokens as f64 / generation_seconds
            } else {
                0.0
            };

            tracing::info!(
                ?stop_reason,
                input_tokens = usage.input_tokens,
                output_tokens = usage.output_tokens,
                "Qwen3 completion stopped"
            );

            if let Err(error) = &result
                && !retried_memory
                && usage.output_tokens == 0
                && model.device().is_metal()
                && error.to_string().contains("Insufficient Memory")
            {
                retried_memory = true;
                prefill_chunk = 128;
                let _ = model.device().synchronize();
                continue;
            }

            if repeated_answer && !invalid_tool {
                if retried_repetition {
                    return Err(nim_error::Diagnostic::message(format!(
                        "Qwen3 answer stopped due to repetition after retry (input tokens: {}, output tokens: {})",
                        usage.input_tokens, usage.output_tokens
                    )));
                }

                if let Some(emit) = &mut emit {
                    emit(nim_chat::ChatMessageContentEvent::Reset)?;
                }

                retried_repetition = true;
                continue;
            }

            match result {
                Ok(Some(body)) => {
                    return Ok(Response {
                        meta: Default::default(),
                        usage,
                        stop_reason: stop_reason.unwrap_or(StopReason::TokenLimit),
                        body,
                    });
                }
                Ok(None) if invalid_tool && !retried_tool => {
                    if let Some(emit) = &mut emit {
                        emit(nim_chat::ChatMessageContentEvent::Reset)?;
                    }

                    retried_tool = true;
                }
                Ok(None) if !invalid_tool && chat.max_thinking_tokens.is_some() && !retried_thinking => {
                    if let Some(emit) = &mut emit {
                        emit(nim_chat::ChatMessageContentEvent::Reset)?;
                    }

                    chat.max_thinking_tokens = None;
                    retried_thinking = true;
                }
                Ok(None) => {
                    let reason = if invalid_tool {
                        "an invalid tool call"
                    } else {
                        "no valid answer"
                    };

                    return Err(nim_error::Diagnostic::message(format!(
                        "Qwen3 produced {reason} (stop reason: {stop_reason:?}, input tokens: {}, output tokens: {})",
                        usage.input_tokens, usage.output_tokens
                    )));
                }
                Err(error) => {
                    return Err(nim_error::Diagnostic::message(format!(
                        "Qwen3 generation failed (stop reason: {stop_reason:?}, input tokens: {}, output tokens: {}): {error}",
                        usage.input_tokens, usage.output_tokens
                    )));
                }
            }
        }
    }

    fn generate(
        &self,
        model: &Model,
        chat: &Chat,
        emit: &mut Option<&mut dyn FnMut(nim_chat::ChatMessageContentEvent) -> nim_error::Result<()>>,
        prefill_chunk: usize,
    ) -> nim_error::Result<Generation> {
        let tokenizer = model.tokenizer()?;
        let mut chat = chat.clone();
        let respond = chat
            .messages
            .last()
            .is_none_or(|message| !matches!(message, ChatMessage::Agent(_)));
        let thinking_budget = chat.max_thinking_tokens.filter(|_| respond);
        let thinking = thinking_budget.is_some();
        let temperature = chat.temperature.unwrap_or(if thinking { 0.6 } else { 0.7 });
        let top_p = chat.top_p.unwrap_or(if thinking { 0.95 } else { 0.8 });
        let last = chat.messages.len().saturating_sub(1);
        let last_user = chat
            .messages
            .iter()
            .rposition(|message| matches!(message, ChatMessage::User(_)))
            .unwrap_or(chat.messages.len());

        for (index, message) in chat.messages.iter_mut().enumerate() {
            if index > last_user || !respond && index == last {
                continue;
            }

            if let ChatMessage::Agent(agent) = message
                && let Some(ChatMessageContent::Parts(parts)) = &mut agent.content
            {
                parts.retain(|part| !matches!(part, ChatMessageContentPart::Thinking { .. }));

                if parts.is_empty() {
                    agent.content = None;
                }
            }
        }

        if thinking && let Some(ChatMessage::User(user)) = chat.messages.last_mut() {
            user.content.push("\n/think");
        }

        let mut prompt = ChatML.render(&chat)?;

        if respond {
            prompt.push_str(if thinking { "<think>\n" } else { "<think>\n\n</think>\n\n" });
        }

        let encoding = tokenizer.encode(prompt, false).map_err(nim_error::Diagnostic::message)?;
        let ids = encoding.get_ids();
        let max_tokens = nim_ai::output_limit(
            "Qwen3",
            self.context_limit,
            ids.len(),
            Some(chat.max_tokens.unwrap_or(DEFAULT_OUTPUT_TOKENS)),
        )?;
        let opening = tokenizer
            .token_to_id("<think>")
            .ok_or_else(|| nim_error::Diagnostic::message("Qwen3 tokenizer is missing <think>"))?;
        let closing = tokenizer
            .token_to_id("</think>")
            .ok_or_else(|| nim_error::Diagnostic::message("Qwen3 tokenizer is missing </think>"))?;
        let guidance = if thinking {
            tokenizer
                .encode(
                    "\n\nConsidering the limited time, I will give the answer based on my reasoning now.\n</think>\n\n",
                    false,
                )
                .map_err(nim_error::Diagnostic::message)?
                .get_ids()
                .to_vec()
        } else {
            Vec::new()
        };

        if thinking && guidance.iter().filter(|token| **token == closing).count() != 1 {
            return Err(nim_error::Diagnostic::message(
                "Qwen3 tokenizer cannot encode the thinking transition",
            ));
        }

        let (thinking_limit, can_guide) = if let Some(max_thinking_tokens) = thinking_budget {
            if max_tokens < MIN_THINKING_TOKENS + 4 {
                return Err(nim_error::Diagnostic::message(
                    "Qwen3 output limit leaves no room for thinking and an answer",
                ));
            }

            let reserve = ANSWER_RESERVE.min(max_tokens / 2).min(max_tokens - MIN_THINKING_TOKENS - 2);
            let available = max_tokens - reserve - 1;
            let can_guide = available >= MIN_THINKING_TOKENS + guidance.len();
            let limit = available - if can_guide { guidance.len() } else { 1 };

            (limit.min(max_thinking_tokens), can_guide)
        } else {
            (0, false)
        };

        let stops = ["<|im_end|>", "<|endoftext|>"]
            .iter()
            .map(|token| {
                tokenizer
                    .token_to_id(token)
                    .ok_or_else(|| nim_error::Diagnostic::message(format!("Qwen3 tokenizer is missing {token}")))
            })
            .collect::<Result<Vec<_>, _>>()?;

        let mut constraint = if chat.tools.is_empty() {
            None
        } else {
            Some(ToolConstraint::new(tokenizer, &stops)?)
        };

        let mut network = self
            .model
            .lock()
            .map_err(|_| nim_error::Diagnostic::message("Qwen3 model lock poisoned"))?;

        network.clear_kv_cache();

        let mut stop_reason = None;
        let mut consumed = 0;
        let mut generation_seconds = 0.0;
        let mut invalid_tool = false;
        let mut repeated_answer = false;
        let result = (|| {
            let mut input = Tensor::from_slice(ids, (1, ids.len()), model.device())?;
            let mut offset = 0;
            let mut output = if thinking { vec![opening] } else { Vec::new() };
            let mut reasoning = Vec::new();
            let mut answer = Vec::new();
            let mut sampler = QwenSampler::with_top_k(temperature, top_p, Some(20));
            let presence_penalty = chat
                .presence_penalty
                .unwrap_or(if matches!(&*network, Qwen3Runtime::Quantized(_)) {
                    1.5
                } else {
                    0.0
                });
            let mut presence = (presence_penalty > 0.0).then(|| Presence::new(presence_penalty, tokenizer));
            let mut thinking_open = thinking;
            let mut forced = VecDeque::new();
            let mut guided = false;
            let mut finished = false;
            let started_at = Instant::now();
            let mut snapshot_at = started_at - std::time::Duration::from_millis(20);
            #[cfg(target_os = "macos")]
            if let Ok(device) = model.device().as_metal_device() {
                tracing::debug!(
                    allocated_bytes = device.metal_device().current_allocated_size(),
                    recommended_bytes = device.metal_device().recommended_max_working_set_size(),
                    input_tokens = ids.len(),
                    prefill_chunk,
                    "Qwen3 Metal memory before prefill"
                );
            }
            let generated: nim_error::Result<Option<()>> = (|| {
                while consumed < max_tokens {
                    let logits = network.forward(&input, offset, prefill_chunk)?.to_device(&Device::Cpu)?;
                    #[cfg(target_os = "macos")]
                    if consumed == 0
                        && let Ok(device) = model.device().as_metal_device()
                    {
                        tracing::debug!(
                            allocated_bytes = device.metal_device().current_allocated_size(),
                            recommended_bytes = device.metal_device().recommended_max_working_set_size(),
                            "Qwen3 Metal memory after prefill"
                        );
                    }
                    let token = if let Some(token) = forced.pop_front() {
                        token
                    } else {
                        let history = &answer[answer.len().saturating_sub(64)..];
                        let in_tool = if chat.tools.is_empty() || answer.is_empty() {
                            false
                        } else {
                            let text = tokenizer.decode(&answer, false).map_err(nim_error::Diagnostic::message)?;
                            text.rfind("<tool_call>")
                                .is_some_and(|start| text.rfind("</tool_call>").is_none_or(|end| start > end))
                        };

                        let logits = if history.is_empty() || in_tool {
                            logits
                        } else {
                            apply_repeat_penalty(&logits, 1.1, history)?
                        };

                        let logits = if !thinking_open && let Some(presence) = &presence {
                            presence.apply(&logits)?
                        } else {
                            logits
                        };

                        if !thinking_open && let Some(constraint) = &mut constraint {
                            let mask = constraint.mask()?;
                            let mut values = logits.to_vec1::<f32>()?;
                            let mut allowed = false;

                            for (index, value) in values.iter_mut().enumerate() {
                                if index >= mask.len() || !mask.is_allowed(index as u32) {
                                    *value = f32::NEG_INFINITY;
                                } else if value.is_finite() {
                                    allowed = true;
                                }
                            }

                            if !allowed {
                                return Err(nim_error::Diagnostic::message("tool constraints produced no usable logits"));
                            }

                            sampler.sample(&Tensor::from_vec(values, logits.dim(0)?, &Device::Cpu)?)?
                        } else {
                            sampler.sample(&logits)?
                        }
                    };

                    consumed += 1;

                    if guided {
                        if token == closing {
                            output.push(token);
                        }

                        if forced.is_empty() {
                            guided = false;
                            thinking_open = false;
                            stop_reason = None;
                        }
                    } else if thinking_open {
                        if token == closing {
                            output.push(token);
                            thinking_open = false;
                            tracing::debug!(tokens = reasoning.len(), reason = "natural", "Qwen3 thinking finished");
                        } else if stops.contains(&token) {
                            stop_reason = Some(StopReason::EndToken);
                            return Ok(None);
                        } else if token == opening {
                            tracing::debug!("Qwen3 generated a nested thinking tag");
                        } else {
                            reasoning.push(token);
                            output.push(token);

                            if let Some(repeated) = repetition::repeated(&reasoning) {
                                stop_reason = Some(StopReason::Repetition);
                                tracing::debug!(tokens = reasoning.len(), reason = "repetition", "Qwen3 thinking stopped");
                                reasoning.truncate(reasoning.len() - repeated);
                                output.truncate(output.len() - repeated);

                                let text = tokenizer.decode(&reasoning, false).map_err(nim_error::Diagnostic::message)?;

                                if reasoning.len() < MIN_THINKING_TOKENS || text.trim().is_empty() {
                                    return Ok(None);
                                }

                                if !can_guide || consumed + guidance.len() + 2 > max_tokens {
                                    return Ok(None);
                                }

                                let mut context = ids.to_vec();

                                context.extend_from_slice(&output[1..]);
                                input = Tensor::from_slice(&context, (1, context.len()), model.device())?;
                                offset = 0;
                                network.clear_kv_cache();
                                forced.extend(guidance.iter().copied());
                                guided = true;
                                continue;
                            }

                            if reasoning.len() >= thinking_limit {
                                if can_guide {
                                    tracing::debug!(tokens = reasoning.len(), reason = "budget", "Qwen3 thinking stopped");
                                    forced.extend(guidance.iter().copied());
                                    guided = true;
                                } else if reasoning.len() > thinking_limit {
                                    stop_reason = Some(StopReason::TokenLimit);
                                    return Ok(None);
                                }
                            }
                        }
                    } else if stops.contains(&token) {
                        stop_reason = Some(StopReason::EndToken);
                        tracing::debug!(tokens = answer.len(), reason = "natural", "Qwen3 answer finished");
                        finished = true;
                        break;
                    } else if token == closing
                        && tokenizer
                            .decode(&answer, false)
                            .map_err(nim_error::Diagnostic::message)?
                            .trim()
                            .is_empty()
                    {
                        offset += input.dim(1)?;
                        input = Tensor::from_slice(&[token], (1, 1), model.device())?;
                        continue;
                    } else {
                        if let Some(constraint) = &mut constraint {
                            constraint.consume(token)?;
                        }

                        answer.push(token);
                        output.push(token);

                        if let Some(presence) = &mut presence {
                            presence.observe(tokenizer, token)?;
                        }

                        if let Some(repeated) = repetition::repeated(&answer) {
                            stop_reason = Some(StopReason::Repetition);
                            repeated_answer = true;

                            let text = tokenizer.decode(&output, false).map_err(nim_error::Diagnostic::message)?;

                            if has_tool_call(&text) {
                                tracing::warn!(output = %text, "Qwen3 tool call stopped due to repetition");
                            }

                            output.truncate(output.len() - repeated);
                            answer.truncate(answer.len() - repeated);
                            tracing::debug!(tokens = answer.len(), reason = "repetition", "Qwen3 answer stopped");
                            finished = true;
                            break;
                        }
                    }

                    if let Some(emit) = &mut *emit
                        && snapshot_at.elapsed() >= std::time::Duration::from_millis(20)
                    {
                        let text = tokenizer.decode(&output, false).map_err(nim_error::Diagnostic::message)?;
                        emit(crate::qwen::snapshot(&text))?;
                        snapshot_at = Instant::now();
                    }

                    offset += input.dim(1)?;
                    input = Tensor::from_slice(&[token], (1, 1), model.device())?;
                }

                Ok(Some(()))
            })();

            generation_seconds = started_at.elapsed().as_secs_f64();

            if generated?.is_none() {
                return Ok(None);
            }

            if stop_reason.is_none() {
                stop_reason = Some(StopReason::TokenLimit);
            }

            let text = tokenizer.decode(&output, false).map_err(nim_error::Diagnostic::message)?;
            let answer_text = tokenizer.decode(&answer, false).map_err(nim_error::Diagnostic::message)?;

            if has_tool_call(&answer_text) && !matches!(stop_reason, Some(StopReason::EndToken)) {
                tracing::warn!(?stop_reason, output = %text, "Qwen3 stopped before completing a tool call");
                invalid_tool = true;
                return Ok(None);
            }

            if !finished {
                tracing::debug!(tokens = consumed, reason = "budget", "Qwen3 output stopped");
            }

            let message = match nim_chat::format::chatml::parse_agent_message(&mut Parser::from_src(&text)) {
                Ok(message) => message,
                Err(error) if has_tool_call(&answer_text) => {
                    tracing::warn!(%error, output = %text, "Qwen3 tool call could not be parsed");
                    invalid_tool = true;
                    return Ok(None);
                }
                Err(error) => return Err(error),
            };

            if has_tool_call(&answer_text) && message.tool_calls.is_empty() {
                tracing::warn!(output = %text, "Qwen3 output contained no parsed tool calls");
                invalid_tool = true;
                return Ok(None);
            }

            let has_answer = match &message.content {
                Some(ChatMessageContent::String(text)) => !text.trim().is_empty(),
                Some(ChatMessageContent::Parts(parts)) => parts.iter().any(|part| match part {
                    ChatMessageContentPart::Thinking { .. } => false,
                    ChatMessageContentPart::Text { text } => !text.trim().is_empty(),
                    _ => true,
                }),
                _ => false,
            };

            if !has_answer && message.tool_calls.is_empty() {
                return Err(nim_error::Diagnostic::message("Qwen3 stopped without an answer"));
            }

            if let Some(emit) = &mut *emit {
                emit(crate::qwen::snapshot(&text))?;
            }

            Ok(Some(message))
        })();

        network.clear_kv_cache();

        let usage = Usage {
            input_tokens: ids.len(),
            output_tokens: consumed,
            total_tokens: ids.len() + consumed,
            tokens_per_second: if generation_seconds > 0.0 {
                consumed as f64 / generation_seconds
            } else {
                0.0
            },
        };

        Ok(Generation {
            result,
            stop_reason,
            usage,
            invalid_tool,
            repeated_answer,
        })
    }
}

impl Complete for Qwen3Generator {
    fn complete<'a>(
        &'a self,
        model: &'a Model,
        chat: Chat,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Response<ChatAgentMessage>>> + Send + 'a>> {
        Box::pin(async move {
            chat.validate()?;

            if chat.beams.is_some_and(|beams| beams != 1) {
                return Err(nim_error::Diagnostic::message("Qwen3 completion supports one beam"));
            }

            self.one(model, chat, None)
        })
    }
}

impl nim_ai::StreamComplete for Qwen3Generator {
    fn stream_complete(self: std::sync::Arc<Self>, model: Model, chat: Chat) -> nim_ai::CompletionStream {
        let (sender, receiver) = tokio::sync::mpsc::channel(16);
        tokio::task::spawn_blocking(move || {
            let mut last = Instant::now() - std::time::Duration::from_millis(20);
            let mut sequence = 0;
            let mut previous = Vec::new();
            let mut pending = None;
            let mut emit = |event| {
                if sender.is_closed() {
                    return Err(nim_error::Diagnostic::message("completion stream closed"));
                }

                if matches!(event, nim_chat::ChatMessageContentEvent::Replace { .. })
                    && last.elapsed() < std::time::Duration::from_millis(20)
                {
                    pending = Some(event);
                    return Ok(());
                }

                pending = None;
                let Some(event) = crate::qwen::incremental(&mut previous, event) else {
                    return Ok(());
                };

                last = Instant::now();
                sequence += 1;
                sender
                    .blocking_send(Ok(nim_chat::ChatMessageEvent {
                        sequence,
                        content: event,
                    }))
                    .map_err(|_| nim_error::Diagnostic::message("completion stream closed"))
            };

            let result = chat.validate().and_then(|_| {
                if chat.beams.is_some_and(|beams| beams != 1) {
                    return Err(nim_error::Diagnostic::message("completion supports one beam"));
                }

                self.one(&model, chat, Some(&mut emit))
            });

            drop(emit);

            if result.is_ok()
                && let Some(event) = pending.take()
                && let Some(event) = crate::qwen::incremental(&mut previous, event)
            {
                sequence += 1;
                let _ = sender.blocking_send(Ok(nim_chat::ChatMessageEvent {
                    sequence,
                    content: event,
                }));
            }

            let event = result.map(|response| nim_chat::ChatMessageEvent {
                sequence: sequence + 1,
                content: nim_chat::ChatMessageContentEvent::Complete { response },
            });

            let _ = sender.blocking_send(event);
        });

        Box::pin(futures_util::stream::unfold(receiver, |mut receiver| async move {
            receiver.recv().await.map(|event| (event, receiver))
        }))
    }
}

impl Summarize for Qwen3Generator {
    fn summarize<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: SummarizeOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<TextOutput>>> + Send + 'a>> {
        Box::pin(async move {
            options.validate()?;

            let mut output = Vec::with_capacity(input.len());

            for bytes in input {
                let text = std::str::from_utf8(bytes).map_err(nim_error::Diagnostic::from)?;
                let prompt = concat!(
                    "Summarize the text concisely and accurately, using only information present in the text. ",
                    "Return only the summary.",
                );

                let chat = Chat {
                    messages: vec![
                        ChatUserMessage {
                            name: None,
                            content: ChatMessageContent::String(format!("{prompt}\n\n{text}")),
                            extra: Default::default(),
                        }
                        .into(),
                    ],
                    beams: options.beams,
                    max_tokens: options.max_tokens,
                    ..Default::default()
                };

                let response = self.complete(model, chat).await?;

                output.push(TextOutput {
                    text: nim_ai::tasks::response_text(response.body.content),
                    confidence: None,
                });
            }

            Ok(output)
        })
    }
}

fn has_tool_call(text: &str) -> bool {
    let mut parser = Parser::from_src(text);

    while !parser.is_eof() {
        if let Some(end) = parser.seek_code_end(parser.span().start()) {
            let _ = parser.take_to_offset(end);
        } else if parser.starts_with("<tool_call") {
            return true;
        } else {
            parser.take_char();
        }
    }

    false
}
