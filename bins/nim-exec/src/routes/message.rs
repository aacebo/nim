use futures_util::StreamExt;
use nim::{runtime::Transform, signals::Signal, state::Message};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_interpretation_completed(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    respond(&ctx, &signal.content, None, None).await
}

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_response_retry(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    let nim::state::CountOrArray::Array(tasks) = &signal.content.tasks else {
        return Ok(());
    };

    let reserved = tasks
        .iter()
        .filter(|task| task.name == "nim.message.response")
        .max_by_key(|task| (task.created_at, task.id));

    let Some(reserved) = reserved.filter(|task| matches!(task.status, nim::state::TaskStatus::Pending)) else {
        return Ok(());
    };

    let response = ctx.services().messages().find_by_id(signal.content.id).await?;
    let request_id = response
        .reply_to_id
        .ok_or_else(|| nim::error::Diagnostic::message("response has no request"))?;
    let request = ctx.services().messages().find_by_id(request_id).await?;

    if request.chat_id != response.chat_id || !matches!(request.content, nim::chat::ChatMessage::User(_)) {
        return Err(nim::error::Diagnostic::message("invalid response request"));
    }

    let mut cursor = None;
    let task = loop {
        let page = ctx
            .services()
            .tasks()
            .find_by_message_id(
                response.id,
                nim::state::Page {
                    cursor,
                    limit: 100,
                    direction: nim::state::Direction::Desc,
                },
            )
            .await?;

        if let Some(task) = page.data.into_iter().find(|task| task.name == "nim.message.response") {
            break Some(task);
        }

        let Some(next) = page.next else {
            break None;
        };

        cursor = Some(next);
    };

    let Some(task) = task.filter(|task| {
        matches!(
            task.status,
            nim::state::TaskStatus::Pending | nim::state::TaskStatus::Started { .. }
        )
    }) else {
        return Ok(());
    };

    let task_id = task.id;

    if task_id != reserved.id {
        return Ok(());
    }

    if !ctx
        .services()
        .tasks()
        .start_message_retry(task_id, chrono::Utc::now())
        .await?
    {
        return Ok(());
    }

    respond(&ctx, &request, Some(response), Some(task_id)).await
}

async fn respond(
    ctx: &SignalContext,
    request: &Message,
    response: Option<Message>,
    retry_task: Option<nim::state::TaskId>,
) -> nim::error::Result<()> {
    let mut active_task = retry_task.map(|id| (id, chrono::Utc::now()));
    let result = async {
        let message = ctx.services().messages().find_by_id(request.id).await?;
        let replies = ctx
            .services()
            .messages()
            .find_by_reply_to_id(
                message.id,
                nim::state::Page {
                    cursor: None,
                    limit: 500,
                    direction: nim::state::Direction::Desc,
                },
            )
            .await?;

        if retry_task.is_none() && replies.data.iter().any(|reply| {
            matches!(&reply.content, nim::chat::ChatMessage::Agent(agent) if agent.content.is_some() && agent.tool_calls.is_empty())
        }) {
            return Ok(());
        }

        let response_message = if let Some(response) = response.or_else(|| {
            replies.data.into_iter().find(|reply| {
                matches!(&reply.content, nim::chat::ChatMessage::Agent(agent) if agent.content.is_none() && agent.tool_calls.is_empty())
            })
        }) {
            response
        } else {
            ctx.services()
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
                    context: message.context.clone(),
                    artifacts: Default::default(),
                })
                .await?
        };

        let chat = ctx.services().chats().find_by_id(message.chat_id).await?;
        let previous = if let Some(id) = chat.last_message_id {
            let last = ctx.services().messages().find_by_id(id).await?;

            if last.id != message.id && last.id != response_message.id && last.reply_to_id != Some(message.id) {
                Some((last.id, last.created_at))
            } else {
                None
            }
        } else {
            None
        };

        if previous.is_none() {
            ctx.services()
                .chats()
                .update(
                    message.chat_id,
                    nim::state::ChatUpdate {
                        last_message_id: Some(response_message.id),
                        last_message_at: Some(response_message.created_at),
                        ..Default::default()
                    },
                )
                .await?;
        }

        let task = if let Some(id) = retry_task {
            ctx.services().tasks().find_by_id(id).await?
        } else {
            let task = ctx
                .services()
                .tasks()
                .create(nim::state::TaskCreate {
                    parent_id: None,
                    name: "nim.message.response".into(),
                    source: nim::state::Source::System,
                })
                .await?;

            active_task = Some((task.id, chrono::Utc::now()));
            ctx.services()
                .messages()
                .link_task(response_message.id, task.id, None)
                .await?;

            ctx.services().messages().link_task(message.id, task.id, None).await?;
            task
        };

        let started_at = chrono::Utc::now();
        active_task = Some((task.id, started_at));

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

        let event = ctx
            .services()
            .tasks()
            .create_event(
                task.id,
                "nim.message.response.started",
                nim::state::TaskContent::Json {
                    json: serde_json::json!({
                        "chat_id": message.chat_id,
                        "request_id": message.id,
                        "response_id": response_message.id,
                        "task_id": task.id,
                    }),
                },
            )
            .await?;

        ctx.signals().publish(event.name.clone(), &event).await?;

        let mut sequence = 0;

        if retry_task.is_some() {
            let mut groups = Vec::new();
            let mut cursor = None;

            loop {
                let page = ctx
                    .services()
                    .tasks()
                    .find_events(
                        task.id,
                        nim::state::Page {
                            cursor,
                            limit: 100,
                            direction: nim::state::Direction::Asc,
                        },
                    )
                    .await?;
                groups.extend(page.data);
                cursor = page.next;

                if cursor.is_none() {
                    break;
                }
            }

            let groups = groups.into_iter().filter_map(|entry| match entry {
                nim::state::TaskEventEntry::Event { id, name, .. } if name == "nim.message.response.delta" => Some((id, id)),
                nim::state::TaskEventEntry::Group {
                    first_id, last_id, name, ..
                } if name == "nim.message.response.delta" => Some((first_id, last_id)),
                _ => None,
            });

            let mut last_round = None;

            for (first, last) in groups {
                let mut cursor = None;

                loop {
                    let page = ctx
                        .services()
                        .tasks()
                        .find_event_group(
                            task.id,
                            first,
                            last,
                            nim::state::Page {
                                cursor,
                                limit: 50,
                                direction: nim::state::Direction::Asc,
                            },
                        )
                        .await?;

                    for event in &page.data {
                        let nim::state::TaskContent::Json { json } = &event.content else {
                            continue;
                        };

                        let event_sequence = json
                            .get("sequence")
                            .and_then(serde_json::Value::as_u64)
                            .ok_or_else(|| nim::error::Diagnostic::message("response event has no sequence"))?;
                        let event_round = json
                            .get("round")
                            .and_then(serde_json::Value::as_u64)
                            .ok_or_else(|| nim::error::Diagnostic::message("response event has no round"))?;
                        sequence = sequence.max(usize::try_from(event_sequence)?);
                        last_round = Some(last_round.map_or(event_round, |round: u64| round.max(event_round)));
                    }

                    cursor = page.next;

                    if cursor.is_none() {
                        break;
                    }
                }
            }

            if let Some(last_round) = last_round {
                for round in 0..=last_round {
                    sequence += 1;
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
                                    "task_id": task.id,
                                    "sequence": sequence,
                                    "round": round,
                                    "attempt": 0,
                                    "resume": round == 0,
                                    "event": {"type": "reset"},
                                }),
                            },
                        )
                        .await?;
                    ctx.signals().publish(event.name.clone(), &event).await?;
                }
            }
        }

        process_response(ctx, &message, &response_message, &task, started_at, previous, sequence).await
    }
    .await;

    if let Err(error) = &result {
        tracing::error!(%error, "message response failed");

        if let Some((task_id, started_at)) = active_task {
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
                            "request": request,
                            "task_id": task_id,
                            "reason": error.to_string(),
                        }),
                    },
                )
                .await?;

            ctx.signals().publish(event.name.clone(), &event).await?;
        } else {
            ctx.signals()
                .publish(
                    "nim.message.response.failed",
                    serde_json::json!({
                        "request": request,
                        "reason": error.to_string(),
                    }),
                )
                .await?;
        }
    }

    Ok(())
}

async fn process_response(
    ctx: &SignalContext,
    message: &Message,
    response_message: &Message,
    task: &nim::state::Task,
    started_at: chrono::DateTime<chrono::Utc>,
    previous: Option<(nim::state::MessageId, chrono::DateTime<chrono::Utc>)>,
    mut sequence: usize,
) -> nim::error::Result<()> {
    let mut messages = ctx
        .services()
        .messages()
        .find_history(message.chat_id, message.id, 100)
        .await?
        .data;

    messages.sort_by_key(|value| (value.created_at, value.id));
    let mut final_responses = Vec::new();
    messages.retain(|value| {
        if matches!(&value.content, nim::chat::ChatMessage::Agent(agent) if agent.tool_calls.is_empty())
            && value.reply_to_id.is_some()
        {
            if value.content.content().is_some() {
                final_responses.push(value.clone());
            }

            false
        } else {
            true
        }
    });

    for response in final_responses {
        let position = messages
            .iter()
            .rposition(|item| item.reply_to_id == response.reply_to_id || Some(item.id) == response.reply_to_id);
        messages.insert(position.map_or(messages.len(), |position| position + 1), response);
    }

    messages.push(message.clone());

    let mut history = Vec::with_capacity(messages.len());
    let mut documents = Vec::new();

    for item in &messages {
        history.push(item.transform(&ctx.runtime().context()?).await?);

        for artifact in &item.artifacts {
            documents.push(artifact.transform(&ctx.runtime().context()?).await?);
        }
    }

    let mut request = format!(
        "Current request: {}",
        Transform::<String>::transform(message, &ctx.runtime().context()?).await?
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
        let previous: String = previous.transform(&ctx.runtime().context()?).await?;

        request.push_str("\nPrevious message: ");
        request.push_str(&previous);
    }

    let mermaid = request.to_lowercase().contains("mermaid")
        || request.to_lowercase().contains("data")
        || request.to_lowercase().contains("diagram")
        || request.to_lowercase().contains("show");
    let response = ctx
        .runtime()
        .pipelines()?
        .text()
        .complete(nim::runtime::TextCompleteOptions {
            model: "Qwen/Qwen2.5-1.5B-Instruct-GGUF".parse()?,
            instructions: Some(vec![
                "Predict the minimum reasoning effort needed to answer the following request reliably.".into(),
                "Requests that require multiple tool executions, complex thinking, or multi-step tasks should be `large` or `xlarge`.".into(),
                "Reply with exactly one word: small, medium, large, or xlarge.\n".into(),
                "# `small`".into(),
                "Minimal reasoning and analysis. Suitable for straightforward questions, simple instructions, and well-defined tasks.\n".into(),
                "# `medium`".into(),
                "Limited reasoning and analysis. Suitable for routine tasks requiring basic interpretation, contextual understanding, or a few logical steps.\n".into(),
                "# `large`".into(),
                "Extensive reasoning and analysis. Suitable for complex problems requiring careful planning, evaluation of alternatives, and validation of conclusions.\n".into(),
                "# `xlarge`".into(),
                "Maximum reasoning and analytical effort. Suitable for highly complex or ambiguous problems requiring deep investigation, multi-step reasoning, and thorough verification.".into(),
            ]),
            chat: nim::chat::Chat {
                messages: vec![nim::chat::ChatUserMessage {
                    name: None,
                    content: nim::chat::ChatMessageContent::String(request),
                    extra: Default::default(),
                }
                .into()],
                max_tokens: Some(12),
                temperature: Some(0.0),
                top_p: Some(1.0),
                ..Default::default()
            },
        })
        .await?;
    let label = match response.body.content {
        Some(nim::chat::ChatMessageContent::String(value)) => value,
        Some(nim::chat::ChatMessageContent::Parts(parts)) => parts
            .into_iter()
            .filter_map(|part| match part {
                nim::chat::ChatMessageContentPart::Text { text } => Some(text),
                _ => None,
            })
            .collect(),
        _ => String::new(),
    };

    let effort = match label.trim().to_ascii_lowercase().as_str() {
        "medium" => nim::state::EffortLabel::Medium,
        "large" => nim::state::EffortLabel::Large,
        "xlarge" | "x-large" | "x_large" => nim::state::EffortLabel::XLarge,
        _ => nim::state::EffortLabel::Small,
    };

    let mut content = ctx.services().messages().find_by_id(message.id).await?.content;

    if let nim::chat::ChatMessage::User(user) = &mut content {
        user.extra.insert("effort".into(), serde_json::to_value(effort)?);
        ctx.services()
            .messages()
            .update(
                message.id,
                nim::state::MessageUpdate {
                    content: Some(content),
                    ..Default::default()
                },
            )
            .await?;
    }

    let updated = ctx.services().messages().find_by_id(message.id).await?;
    ctx.signals().publish("nim.message.updated", updated).await?;

    let mut chat = nim::chat::Chat {
        messages: history,
        documents,
        tools: ctx.runtime().tools().await?,
        max_thinking_tokens: match effort {
            nim::state::EffortLabel::Small => None,
            nim::state::EffortLabel::Medium => None,
            nim::state::EffortLabel::Large => Some(500),
            nim::state::EffortLabel::XLarge => Some(1500),
            _ => return Err(nim::error::Diagnostic::message("unsupported effort type")),
        },
        ..Default::default()
    };

    let mut instructions = vec![
        "You are a neural intelligence mesh named `nim`.".into(),
        format!("Today's current date/time is `{}`.\n", chrono::Utc::now()),
        // Media
        "# High Priority Media Rules".into(),
        "- Always reference Documents (aka Artifacts) provided by the user.\n".into(),
        // Tools
        "# High Priority Tool Rules".into(),
        "- A small set of tools are loaded by default, others are available via `tool_search` tool.".into(),
        "- **Never ask the user for permission to use a tool**!".into(),
        "- Copy user-provided paths exactly, including every slash, space, character, and capitalization".into(),
        "- Always wrap tool calls in <tool_call>{...}</tool_call>.".into(),
        "- If a path is unclear, ask the user instead of guessing".into(),
        "- Use relevant information already provided in the request or tool results; do not repeat the same search unnecessarily.".into(),
        "- Do not claim a tool succeeded unless its result confirms success.".into(),
    ];

    if mermaid {
        instructions.extend(vec![
            "For Mermaid charts, use the documented syntax.".into(),
            "XY example:".into(),
            "```mermaid".into(),
            "xychart-beta".into(),
            "    title \"Example\"".into(),
            "    x-axis [\"A\", \"B\"]".into(),
            "    y-axis \"Value\" 0 --> 10".into(),
            "    line [2, 5]".into(),
            "```".into(),
            "Pie example:".into(),
            "```mermaid".into(),
            "pie title Example".into(),
            "    \"A\" : 2".into(),
            "    \"B\" : 5".into(),
            "```".into(),
            "Use actual data when available; identify illustrative values.".into(),
        ]);
    }

    let model_id: nim::ai::ModelId = "Qwen/Qwen3-4B-GGUF".parse()?;
    let context = ctx.runtime().context()?.load(&model_id).await?.into_chat(task.id, message.id);
    let mut parts = Vec::new();
    let mut tool_history = Vec::new();
    let mut rounds = 0;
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
            .pipelines()?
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
                            "task_id": task.id,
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

        tool_history.push(agent_message.clone().into());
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

            tool_history.push(tool_message.clone().into());
            chat.messages.push(tool_message.into());
        }
    }

    if parts.is_empty() {
        return Err(nim::error::Diagnostic::message("assistant response has no content"));
    }

    let response_content: nim::chat::ChatMessage = nim::chat::ChatAgentMessage {
        name: None,
        content: Some(nim::chat::ChatMessageContent::Parts(parts)),
        annotations: Default::default(),
        tool_calls: Default::default(),
        extra: [("usage".into(), serde_json::to_value(&usage)?)].into(),
    }
    .into();

    for content in tool_history {
        ctx.services()
            .messages()
            .create(nim::state::MessageCreate {
                chat_id: message.chat_id,
                reply_to_id: Some(message.id),
                content,
                context: message.context.clone(),
                artifacts: Default::default(),
            })
            .await?;
    }

    let response = ctx
        .services()
        .messages()
        .update(
            response_message.id,
            nim::state::MessageUpdate {
                content: Some(response_content),
                ..Default::default()
            },
        )
        .await?;

    ctx.services()
        .chats()
        .update(
            message.chat_id,
            nim::state::ChatUpdate {
                last_message_id: Some(previous.map_or(response.id, |value| value.0)),
                last_message_at: Some(previous.map_or(response.created_at, |value| value.1)),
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

    let result: nim::error::Result<()> = async {
        let event = ctx
            .services()
            .tasks()
            .create_event(
                task.id,
                "nim.message.response.completed",
                nim::state::TaskContent::Json {
                    json: {
                        let mut value = serde_json::to_value(&response)?;
                        value["task_id"] = serde_json::to_value(task.id)?;
                        value
                    },
                },
            )
            .await?;

        ctx.signals().publish(event.name.clone(), &event).await?;
        ctx.signals().publish("nim.message.created", response).await?;
        Ok(())
    }
    .await;

    if let Err(error) = result {
        tracing::error!(%error, "could not publish completed response");
    }

    Ok(())
}
