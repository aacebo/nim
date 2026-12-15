use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use nim_chat::{
    Chat, ChatAgentMessage, ChatMessage, ChatMessageContent, ChatMessageContentPart, ChatUserMessage, Format, Parser, Response,
    StopReason, Usage, format::chatml::ChatML,
};

use nim_ai::{Complete, Model, Summarize, SummarizeOptions, TextOutput};

use crate::qwen::{Presence, QwenSampler, config::Config};

use super::{repetition, tool_constraint::ToolConstraint};

const MIN_THINKING_TOKENS: usize = 16;
const ANSWER_RESERVE: usize = 1024;
const DEFAULT_OUTPUT_TOKENS: usize = 32768;

#[derive(Clone)]
pub struct Qwen3Generator {
    model: Arc<Mutex<crate::qwen::model::QwenModel>>,
    quantized: bool,
    context_limit: usize,
}

struct Generation {
    result: nim_error::Result<Option<ChatAgentMessage>>,
    stop_reason: Option<StopReason>,
    usage: Usage,
    invalid_tool: bool,
    repeated_answer: bool,
}

impl Qwen3Generator {
    pub fn new(
        config: &Config,
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
        quantized: bool,
    ) -> nim_error::Result<Self> {
        if config.use_sliding_window {
            return Err(nim_error::Diagnostic::message("Qwen3 sliding window is unsupported"));
        }

        let model = crate::qwen::model::QwenModel::new(weights, device, crate::qwen::model::QwenConfig::qwen3(config))?;

        Ok(Self {
            model: Arc::new(Mutex::new(model)),
            quantized,
            context_limit: config.max_position_embeddings,
        })
    }

    pub fn from_gguf(config: &Config, path: &std::path::Path, device: burn::tensor::Device) -> nim_error::Result<Self> {
        if config.use_sliding_window {
            return Err(nim_error::Diagnostic::message("Qwen3 sliding window is unsupported"));
        }

        let mut reader = crate::qwen::gguf::Reader::open(path)?;
        reader.validate(config, "qwen3")?;
        let context_limit = reader.context_limit("qwen3", config.max_position_embeddings)?;
        let model = crate::qwen::model::QwenModel::from_gguf(&mut reader, device, crate::qwen::model::QwenConfig::qwen3(config))?;

        Ok(Self {
            model: Arc::new(Mutex::new(model)),
            quantized: true,
            context_limit,
        })
    }

    fn one(
        &self,
        model: &Model,
        mut chat: Chat,
        mut emit: Option<&mut dyn FnMut(nim_chat::ChatMessageContentEvent) -> nim_error::Result<()>>,
        cancelled: &dyn Fn() -> bool,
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
        let mut retried_repetition = false;
        loop {
            let Generation {
                result,
                stop_reason,
                usage: attempt_usage,
                invalid_tool,
                repeated_answer,
            } = self.generate(model, &chat, &mut emit, cancelled).map_err(|error| {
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
        cancelled: &dyn Fn() -> bool,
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

        let model_guard = loop {
            if cancelled() {
                return Err(nim_error::Diagnostic::message("Qwen3 completion cancelled"));
            }

            match self.model.try_lock() {
                Ok(model) => break model,
                Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(5)),
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    return Err(nim_error::Diagnostic::message("Qwen3 model lock poisoned"));
                }
            }
        };
        let mut network = model_guard.clone();
        let prefill_chunk = network.prefill_chunk_size();

        network.clear_kv_cache();

        let mut stop_reason = None;
        let mut consumed = 0;
        let mut generation_seconds = 0.0;
        let mut invalid_tool = false;
        let mut repeated_answer = false;
        let result = (|| {
            let mut input = ids.to_vec();
            let mut offset = 0;
            let mut output = if thinking { vec![opening] } else { Vec::new() };
            let mut reasoning = Vec::new();
            let mut answer = Vec::new();
            let mut sampler = QwenSampler::with_top_k(temperature, top_p, Some(20));
            let presence_penalty = chat.presence_penalty.unwrap_or(if self.quantized { 1.5 } else { 0.0 });
            let mut presence = (presence_penalty > 0.0).then(|| Presence::new(presence_penalty, tokenizer));
            let mut thinking_open = thinking;
            let mut forced = VecDeque::new();
            let mut guided = false;
            let mut finished = false;
            let started_at = Instant::now();
            let mut snapshot_at = started_at - std::time::Duration::from_millis(20);
            let mut logged_at = started_at;
            tracing::info!(target: "nim_ai::models", model = %model.id().name(), input_tokens = ids.len(), max_tokens, "generating model response");
            let generated: nim_error::Result<Option<()>> = (|| {
                while consumed < max_tokens {
                    let mut logits = network
                        .forward_tokens_with_cancellation(&input, offset, prefill_chunk, cancelled)?
                        .try_into_data()
                        .map_err(nim_error::Diagnostic::message)?
                        .try_to_vec::<f32>()
                        .map_err(nim_error::Diagnostic::message)?;

                    if consumed == 0 {
                        tracing::debug!(target: "nim_ai::models", input_tokens = ids.len(), elapsed_seconds = started_at.elapsed().as_secs_f64(), "model prefill completed");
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

                        if !history.is_empty() && !in_tool {
                            crate::qwen::repeat_penalty(&mut logits, 1.1, history);
                        }

                        if !thinking_open && let Some(presence) = &presence {
                            presence.apply(&mut logits);
                        }

                        if !thinking_open && let Some(constraint) = &mut constraint {
                            let mask = constraint.mask()?;
                            let mut values = logits;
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

                            sampler.sample(&values)?
                        } else {
                            sampler.sample(&logits)?
                        }
                    };

                    consumed += 1;

                    if logged_at.elapsed() >= std::time::Duration::from_secs(15) {
                        tracing::info!(target: "nim_ai::models", model = %model.id().name(), output_tokens = consumed, elapsed_seconds = started_at.elapsed().as_secs(), "model generation in progress");
                        logged_at = Instant::now();
                    }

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
                                input = context;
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
                        offset += input.len();
                        input = vec![token];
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
                                tracing::warn!("Qwen3 tool call stopped due to repetition");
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

                    offset += input.len();
                    input = vec![token];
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
                tracing::warn!(?stop_reason, "Qwen3 stopped before completing a tool call");
                invalid_tool = true;
                return Ok(None);
            }

            if !finished {
                tracing::debug!(tokens = consumed, reason = "budget", "Qwen3 output stopped");
            }

            let message = match nim_chat::format::chatml::parse_agent_message(&mut Parser::from_src(&text)) {
                Ok(message) => message,
                Err(_) if has_tool_call(&answer_text) => {
                    tracing::warn!("Qwen3 tool call could not be parsed");
                    invalid_tool = true;
                    return Ok(None);
                }

                Err(_) => return Err(nim_error::Diagnostic::message("Qwen3 output could not be parsed")),
            };

            if has_tool_call(&answer_text) && message.tool_calls.is_empty() {
                tracing::warn!("Qwen3 output contained no parsed tool calls");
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

            let generator = self.clone();
            let model = model.clone();
            let cancellation = crate::qwen::Cancellation::default();
            let cancelled = cancellation.flag.clone();

            let result = tokio::task::spawn_blocking(move || {
                generator.one(&model, chat, None, &|| cancelled.load(std::sync::atomic::Ordering::Relaxed))
            })
            .await
            .map_err(nim_error::Diagnostic::message)?;
            drop(cancellation);
            result
        })
    }
}

impl nim_ai::StreamComplete for Qwen3Generator {
    fn stream_complete(self: std::sync::Arc<Self>, model: Model, chat: Chat) -> nim_ai::CompletionStream {
        let (sender, receiver) = tokio::sync::mpsc::channel(16);
        let errors = sender.clone();
        let worker = tokio::task::spawn_blocking(move || {
            let cancellation = sender.clone();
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

                self.one(&model, chat, Some(&mut emit), &|| cancellation.is_closed())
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

        tokio::spawn(async move {
            if worker.await.is_err() {
                let _ = errors
                    .send(Err(nim_error::Diagnostic::message("Qwen completion worker failed")))
                    .await;
            }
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
