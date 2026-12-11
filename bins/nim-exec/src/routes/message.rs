use futures_util::StreamExt;
use nim::{runtime::Transform, signals::Signal, state::Message};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_interpretation_completed(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    let mut task = None;
    let result = process_response(&ctx, &signal, &mut task).await;

    if let Err(error) = &result {
        tracing::error!(%error, "message response failed");

        if let Some((task_id, started_at, response_id)) = task {
            ctx.services()
                .tasks()
                .update(
                    task_id,
                    nim::state::TaskUpdate {
                        status: Some(nim::state::TaskStatus::Error {
                            reason: error.to_string(),
                            started_at,
                            ended_at: chrono::Utc::now(),
                        }),
                        ..Default::default()
                    },
                )
                .await?;

            let event = ctx
                .services()
                .tasks()
                .create_event(
                    task_id,
                    "nim.message.response.failed",
                    nim::state::TaskContent::Json {
                        json: serde_json::json!({
                            "request": signal.content,
                            "response_id": response_id,
                            "reason": error.to_string(),
                        }),
                    },
                )
                .await?;

            ctx.signals().publish(event.name.clone(), &event).await?;
        } else {
            ctx.signals().publish("nim.message.response.failed", &signal.content).await?;
        }
    }

    Ok(())
}

async fn process_response(
    ctx: &SignalContext,
    signal: &Signal<Message>,
    active_task: &mut Option<(
        nim::state::TaskId,
        chrono::DateTime<chrono::Utc>,
        Option<nim::state::MessageId>,
    )>,
) -> nim::error::Result<()> {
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

    for item in &messages {
        history.push(item.transform(&ctx.runtime().context()).await?);

        for artifact in &item.artifacts {
            documents.push(artifact.transform(&ctx.runtime().context()).await?);
        }
    }

    let mut request = format!(
        "Current request: {}",
        Transform::<String>::transform(&message, &ctx.runtime().context()).await?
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
        let previous: String = previous.transform(&ctx.runtime().context()).await?;

        request.push_str("\nPrevious message: ");
        request.push_str(&previous);
    }

    let classifications = ctx
        .runtime()
        .pipelines()
        .text()
        .classify(
            &[request],
            nim::runtime::TextClassifyOptions {
                model: "valhalla/distilbart-mnli-12-3".parse()?,
                groups: vec![nim::runtime::LabelGroup {
                    labels: Some(vec![
                        nim::state::ComplexityLabel::Low.as_classify_label().into(),
                        nim::state::ComplexityLabel::Medium.as_classify_label().into(),
                        nim::state::ComplexityLabel::High.as_classify_label().into(),
                    ]),
                    hypothesis: Some(nim::state::ComplexityLabel::hypothesis().to_string()),
                    min_score: 0.0,
                    limit: Some(1),
                    ..Default::default()
                }],
                ..Default::default()
            },
        )
        .await?;
    let complexity = classifications
        .first()
        .and_then(|values| values.iter().max_by(|a, b| a.score.total_cmp(&b.score)))
        .ok_or_else(|| nim::error::Diagnostic::message("request complexity classification returned no result"))?;
    let thinking = nim::state::ComplexityLabel::try_from_classify_label(&complexity.label)? != nim::state::ComplexityLabel::Low;
    let mut chat = nim::chat::Chat {
        messages: history,
        documents,
        tools: ctx.runtime().tools().await?,
        thinking,
        ..Default::default()
    };

    let instructions = vec![
        "You are a neural intelligence mesh named `nim`.".into(),
        format!("Today's current date/time is `{}`.", chrono::Utc::now()),
        "Always reference Documents (aka Artifacts) provided by the user.".into(),
        "Use the provided tools when needed to provide an accurate response.".into(),
        "When using a path supplied by the user, copy it exactly into tool arguments without guessing or changing it.".into(),
        "When listing available tools, use their exact names from the provided tool definitions and do not omit any.".into(),
    ];

    let task = ctx
        .services()
        .tasks()
        .create(nim::state::TaskCreate {
            parent_id: None,
            name: "nim.message.response".into(),
            source: nim::state::Source::System,
        })
        .await?;

    let started_at = chrono::Utc::now();
    *active_task = Some((task.id, started_at, None));
    ctx.services()
        .tasks()
        .update(
            task.id,
            nim::state::TaskUpdate {
                status: Some(nim::state::TaskStatus::Started {
                    output: None,
                    started_at,
                }),
                ..Default::default()
            },
        )
        .await?;

    let response = ctx
        .services()
        .messages()
        .create(nim::state::MessageCreate {
            chat_id: message.chat_id,
            reply_to_id: Some(message.id),
            content: nim::chat::ChatAgentMessage {
                name: None,
                content: None,
                annotations: Default::default(),
                tool_calls: Default::default(),
                extra: Default::default(),
            }
            .into(),
            artifacts: Default::default(),
        })
        .await?;

    *active_task = Some((task.id, started_at, Some(response.id)));
    ctx.services().messages().link_task(response.id, task.id, None).await?;
    let event = ctx
        .services()
        .tasks()
        .create_event(
            task.id,
            "nim.message.response.started",
            nim::state::TaskContent::Json {
                json: serde_json::to_value(&response)?,
            },
        )
        .await?;
    ctx.signals().publish(event.name.clone(), &event).await?;

    let model_id: nim::ai::ModelId = "Qwen/Qwen3-1.7B-GGUF".parse()?;
    let context = ctx.runtime().context().load(&model_id).await?.into_chat(task.id, response.id);
    let mut parts = Vec::new();
    let mut rounds = 0;
    let mut sequence = 0;
    let mut generation_seconds = 0.0;
    let mut usage = nim::chat::Usage {
        input_tokens: 0,
        output_tokens: 0,
        total_tokens: 0,
        tokens_per_second: 0.0,
    };

    loop {
        let mut attempt = 0;
        let mut stream = ctx
            .runtime()
            .pipelines()
            .text()
            .stream_complete(nim::runtime::TextCompleteOptions {
                model: model_id.clone(),
                instructions: Some(instructions.clone()),
                chat: chat.clone(),
            })
            .await?;

        let mut completion = None;

        while let Some(event) = stream.next().await {
            let event = event?.content;

            if matches!(event, nim::chat::ChatMessageContentEvent::Reset) {
                attempt += 1;
            }

            sequence += 1;

            let event_content = event;
            let event = ctx
                .services()
                .tasks()
                .create_event(
                    task.id,
                    "nim.message.response.delta",
                    nim::state::TaskContent::Json {
                        json: serde_json::json!({
                            "chat_id": message.chat_id,
                            "request_id": message.id,
                            "response_id": response.id,
                            "sequence": sequence,
                            "round": rounds,
                            "attempt": attempt,
                            "event": &event_content,
                        }),
                    },
                )
                .await?;

            if let Err(error) = ctx.signals().publish(event.name.clone(), &event).await {
                tracing::warn!(%error, "failed to publish response update");
            }

            if let nim::chat::ChatMessageContentEvent::Complete { response } = event_content {
                completion = Some(response);
                break;
            }
        }

        let response = completion.ok_or_else(|| nim::error::Diagnostic::message("completion stream ended without a response"))?;
        let mut agent_message = response.body;

        if response.usage.tokens_per_second > 0.0 {
            generation_seconds += response.usage.output_tokens as f64 / response.usage.tokens_per_second;
        }

        usage.input_tokens += response.usage.input_tokens;
        usage.output_tokens += response.usage.output_tokens;
        usage.total_tokens = usage.input_tokens + usage.output_tokens;
        usage.tokens_per_second = if generation_seconds > 0.0 {
            usage.output_tokens as f64 / generation_seconds
        } else {
            0.0
        };

        tracing::info!(stop_reason = ?response.stop_reason, input_tokens = usage.input_tokens, output_tokens = usage.output_tokens, "chat completion stopped");

        if let Some(content) = &agent_message.content {
            match content {
                nim::chat::ChatMessageContent::String(text) if !text.is_empty() => {
                    parts.push(nim::chat::ChatMessageContentPart::Text { text: text.clone() })
                }
                nim::chat::ChatMessageContent::Parts(content) => parts.extend(content.iter().cloned()),
                _ => {}
            }
        }

        if agent_message.tool_calls.is_empty() {
            break;
        }

        if rounds >= 8 {
            return Err(nim::error::Diagnostic::message("tool call round limit exceeded"));
        }

        rounds += 1;
        agent_message
            .extra
            .insert("usage".into(), serde_json::to_value(&response.usage)?);
        agent_message
            .extra
            .insert("meta".into(), serde_json::to_value(&response.meta)?);
        agent_message
            .extra
            .insert("stop_reason".into(), serde_json::to_value(&response.stop_reason)?);

        ctx.services()
            .messages()
            .create(nim::state::MessageCreate {
                chat_id: message.chat_id,
                reply_to_id: Some(message.id),
                content: agent_message.clone().into(),
                artifacts: Default::default(),
            })
            .await?;

        chat.messages.push(agent_message.clone().into());

        // Tool Calling
        for call in &agent_message.tool_calls {
            let result = match context.call(call).await {
                Ok(content) => content,
                Err(error) => nim::chat::ChatMessageContent::String(format!("Tool failed: {error}")),
            };

            let tool_message = nim::chat::ChatToolMessage {
                tool_call_id: call.id.clone(),
                content: Some(result),
                extra: Default::default(),
            };

            let message = ctx
                .services()
                .messages()
                .create(nim::state::MessageCreate {
                    chat_id: message.chat_id,
                    reply_to_id: Some(message.id),
                    content: tool_message.clone().into(),
                    artifacts: Default::default(),
                })
                .await?;

            ctx.signals().publish("nim.message.created", message).await?;
            chat.messages.push(tool_message.into());
        }
    }

    if parts.is_empty() {
        return Err(nim::error::Diagnostic::message("assistant response has no content"));
    }

    let response = ctx
        .services()
        .messages()
        .update(
            response.id,
            nim::state::MessageUpdate {
                content: Some(
                    nim::chat::ChatAgentMessage {
                        name: None,
                        content: Some(nim::chat::ChatMessageContent::Parts(parts)),
                        annotations: Default::default(),
                        tool_calls: Default::default(),
                        extra: [("usage".into(), serde_json::to_value(&usage)?)].into(),
                    }
                    .into(),
                ),
                ..Default::default()
            },
        )
        .await?;

    ctx.services()
        .chats()
        .update(
            message.chat_id,
            nim::state::ChatUpdate {
                last_message_id: Some(response.id),
                last_message_at: Some(response.created_at),
                ..Default::default()
            },
        )
        .await?;

    ctx.services()
        .tasks()
        .update(
            task.id,
            nim::state::TaskUpdate {
                status: Some(nim::state::TaskStatus::Complete {
                    output: None,
                    started_at,
                    ended_at: chrono::Utc::now(),
                }),
                ..Default::default()
            },
        )
        .await?;

    let event = ctx
        .services()
        .tasks()
        .create_event(
            task.id,
            "nim.message.response.completed",
            nim::state::TaskContent::Json {
                json: serde_json::to_value(&response)?,
            },
        )
        .await?;

    ctx.signals().publish(event.name.clone(), &event).await?;
    ctx.signals().publish("nim.message.created", response).await?;
    Ok(())
}
