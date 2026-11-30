use nim::{signals::Signal, state::Message};

use crate::SignalContext;

use super::tools;

const SIMPLE_REQUEST: &str = "a simple greeting or request that needs no reasoning";
const MEDIUM_REQUEST: &str = "a moderately difficult task requiring some reasoning";
const COMPLEX_REQUEST: &str = "a highly complex task requiring extensive reasoning";

#[tracing::instrument(skip(ctx, signal))]
pub async fn run(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    let message = ctx.services().messages().find_by_id(signal.content.id).await?;
    let mut messages = ctx
        .services()
        .messages()
        .find_history(message.chat_id, message.id, 20)
        .await?
        .data;

    messages.sort_by_key(|value| (value.created_at, value.id));
    messages.push(message.clone());
    let mut history = Vec::with_capacity(messages.len());
    let mut documents = Vec::new();
    let mut timestamps = Vec::with_capacity(messages.len());

    for item in &messages {
        history.push(nim::pipelines::render_message(&ctx.services(), item).await?);
        documents.extend(item.artifacts.iter().map(nim::pipelines::render_document));
        timestamps.push(format!("{}: {}", item.content.role(), item.created_at.to_rfc3339()));
    }

    let mut request = format!(
        "Current request: {}",
        nim::pipelines::render_message_text(&ctx.services(), &message).await?
    );

    for previous in messages
        .iter()
        .rev()
        .skip(1)
        .filter(|value| {
            !matches!(&value.content, nim::chat::ChatMessage::Tool(_))
                && !matches!(&value.content, nim::chat::ChatMessage::Agent(agent) if !agent.tool_calls.is_empty())
        })
        .take(2)
    {
        let previous = nim::pipelines::render_message_text(&ctx.services(), previous).await?;

        request.push_str("\nPrevious message: ");
        request.push_str(&previous);
    }

    let classifications = ctx
        .pipelines()
        .text()
        .classify(
            &[request],
            nim::pipelines::TextClassifyOptions {
                model: "valhalla/distilbart-mnli-12-3".parse()?,
                labels: Some(vec![SIMPLE_REQUEST.into(), MEDIUM_REQUEST.into(), COMPLEX_REQUEST.into()]),
                hypothesis: Some("This is {}.".into()),
                min_score: 0.0,
                limit: Some(1),
                task: nim::pipelines::TaskOptions {
                    sources: vec![message.id.into(), message.chat_id.into()],
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .await?;
    let complexity = classifications
        .first()
        .and_then(|values| values.iter().max_by(|a, b| a.score.total_cmp(&b.score)))
        .ok_or_else(|| nim::error::Diagnostic::message("request complexity classification returned no result"))?;
    let thinking = complexity.label != SIMPLE_REQUEST;
    let mut chat = nim::chat::Chat {
        messages: history,
        documents,
        tools: tools::definitions()?,
        thinking,
        ..Default::default()
    };
    let instructions = vec![
        "You are a neural intelligence mesh named `nim`.".into(),
        format!("Today's current date/time is `{}`", chrono::Utc::now()),
    ];
    let mut parts = Vec::new();
    let mut usage = nim::chat::Usage {
        input_tokens: 0,
        output_tokens: 0,
        total_tokens: 0,
    };
    let mut rounds = 0;

    loop {
        let response = ctx
            .pipelines()
            .text()
            .complete(nim::pipelines::TextCompleteOptions {
                model: "Qwen/Qwen3-1.7B-GGUF".parse()?,
                instructions: Some(instructions.clone()),
                chat: chat.clone(),
                ..Default::default()
            })
            .await?;

        usage.input_tokens += response.usage.input_tokens;
        usage.output_tokens += response.usage.output_tokens;
        usage.total_tokens = usage.input_tokens + usage.output_tokens;
        tracing::info!(stop_reason = ?response.stop_reason, input_tokens = usage.input_tokens, output_tokens = usage.output_tokens, "chat completion stopped");
        let mut assistant = response.body;

        if let Some(content) = &assistant.content {
            match content {
                nim::chat::ChatMessageContent::String(text) if !text.is_empty() => {
                    parts.push(nim::chat::ChatMessageContentPart::Text { text: text.clone() })
                }
                nim::chat::ChatMessageContent::Parts(content) => parts.extend(content.iter().cloned()),
                _ => {}
            }
        }

        if assistant.tool_calls.is_empty() {
            break;
        }

        if rounds >= 8 {
            return Err(nim::error::Diagnostic::message("tool call round limit exceeded"));
        }

        rounds += 1;
        let calls = assistant.tool_calls.clone();
        assistant.extra.insert(
            "completion".into(),
            serde_json::json!({"usage": response.usage, "stop_reason": response.stop_reason, "meta": response.meta}),
        );
        let step: nim::chat::ChatMessage = assistant.into();
        let saved = ctx
            .services()
            .messages()
            .create(nim::state::MessageCreate {
                chat_id: message.chat_id,
                reply_to_id: Some(message.id),
                content: step.clone(),
                artifacts: Default::default(),
            })
            .await?;
        ctx.signals().publish("nim.message.update", saved).await?;
        chat.messages.push(step);

        for call in calls {
            let result = match tools::execute(&call) {
                Ok(widget) => {
                    if let Some(widget) = widget {
                        parts.push(widget.clone());
                        nim::chat::ChatMessageContent::Parts(vec![widget])
                    } else {
                        nim::chat::ChatMessageContent::String("Tool completed successfully.".into())
                    }
                }
                Err(error) => nim::chat::ChatMessageContent::String(format!("Tool failed: {error}")),
            };
            let step: nim::chat::ChatMessage = nim::chat::ChatToolMessage {
                tool_call_id: call.id,
                content: Some(result),
                extra: Default::default(),
            }
            .into();
            let saved = ctx
                .services()
                .messages()
                .create(nim::state::MessageCreate {
                    chat_id: message.chat_id,
                    reply_to_id: Some(message.id),
                    content: step.clone(),
                    artifacts: Default::default(),
                })
                .await?;
            ctx.signals().publish("nim.message.update", saved).await?;
            chat.messages.push(step);
        }
    }

    if parts.is_empty() {
        return Err(nim::error::Diagnostic::message("assistant response has no content"));
    }

    let content = nim::chat::ChatMessageContent::Parts(parts);
    let response = ctx
        .services()
        .messages()
        .create(nim::state::MessageCreate {
            chat_id: message.chat_id,
            reply_to_id: Some(message.id),
            content: nim::chat::ChatAgentMessage {
                name: None,
                content: Some(content),
                annotations: Default::default(),
                tool_calls: Default::default(),
                extra: Default::default(),
            }
            .into(),
            artifacts: Default::default(),
        })
        .await?;

    ctx.signals().publish("nim.message.response", response).await?;
    Ok(())
}
