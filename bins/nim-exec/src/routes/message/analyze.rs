use nim::{signals::Signal, state::Message};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn run(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    let message = signal.content;
    let mut messages = ctx
        .services()
        .messages()
        .find_history(message.chat_id, message.id, 20)
        .await?
        .data;

    messages.sort_by_key(|value| value.created_at);
    messages.push(message.clone());
    let mut history = Vec::with_capacity(messages.len());
    let mut documents = Vec::new();

    for item in &messages {
        history.push(nim::pipelines::render_message(&ctx.services(), item).await?);
        documents.extend(item.artifacts.iter().map(nim::pipelines::render_document));
    }

    let mut schema = serde_json::to_value(schemars::schema_for!(nim::chat::widgets::Widget))?;

    if let Some(definitions) = schema.get_mut("$defs").and_then(serde_json::Value::as_object_mut) {
        for definition in definitions.values_mut() {
            let Some(id) = definition
                .get_mut("properties")
                .and_then(|properties| properties.get_mut("id"))
                .and_then(serde_json::Value::as_object_mut)
            else {
                continue;
            };

            if id.get("$ref").and_then(serde_json::Value::as_str) == Some("#/$defs/ElementId") {
                id.remove("default");
            }
        }
    }

    let assistant = ctx
        .pipelines()
        .text()
        .complete(nim::pipelines::TextCompleteOptions {
            model: "Qwen/Qwen3-1.7B-GGUF".parse()?,
            instructions: Some(vec![
                "You are a neural intelligence mesh named `nim`.".into(),
                format!("Today's current date/time is `{}`", chrono::Utc::now()),
                concat!(
                    "When an interactive control would help the user, you may include a widget in your response. ",
                    "Write it as <widget> followed by a JSON object and </widget>, without a Markdown code fence. ",
                    "The object must have a body array of elements. ",
                    "For example: <widget>{\"body\":[{\"type\":\"text\",\"text\":\"Choose an option\"},",
                    "{\"type\":\"button\",\"text\":\"Continue\",\"action\":{\"type\":\"send\",\"content\":\"Continue\"}}]}</widget>. ",
                    "For a form, use inputs with an id and label, and a submit action: ",
                    "<widget>{\"body\":[{\"type\":\"form\",\"body\":[",
                    "{\"type\":\"text_input\",\"id\":\"name\",\"label\":\"Name\",\"required\":true},",
                    "{\"type\":\"button\",\"text\":\"Submit\",\"action\":",
                    "{\"type\":\"submit\",\"action_id\":\"submit_name\",\"surface\":\"chat\"}}]}]}</widget>. ",
                    "Submitted form values arrive in the chat as JSON. Use normal text when a widget is unnecessary."
                )
                .into(),
                format!("Complete widget JSON Schema: {schema}"),
            ]),
            chat: nim::chat::Chat {
                messages: history,
                documents,
                thinking: true,
                temperature: Some(0.2),
                ..Default::default()
            },
            ..Default::default()
        })
        .await?;

    let content = assistant
        .content
        .ok_or_else(|| nim::error::Diagnostic::message("assistant response has no content"))?;
    let response = ctx
        .services()
        .messages()
        .create(nim::state::MessageCreate {
            chat_id: message.chat_id,
            reply_to_id: Some(message.id),
            role: nim::state::Role::Agent,
            content,
            artifacts: Default::default(),
        })
        .await?;

    ctx.signals().publish("nim.message.response", response).await?;
    Ok(())
}
