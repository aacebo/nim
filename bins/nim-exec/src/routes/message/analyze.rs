use nim::{signals::Signal, state::Message};

use crate::SignalContext;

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
        timestamps.push(format!("{}: {}", item.role, item.created_at.to_rfc3339()));
    }

    let mut request = format!(
        "Current request: {}",
        nim::pipelines::render_message_text(&ctx.services(), &message).await?
    );

    for previous in messages.iter().rev().skip(1).take(2) {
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
    let schema = nim::chat::widgets::schema()?;

    let assistant = ctx
        .pipelines()
        .text()
        .complete(nim::pipelines::TextCompleteOptions {
            model: "Qwen/Qwen3-1.7B-GGUF".parse()?,
            instructions: Some(vec![
                "You are a neural intelligence mesh named `nim`.".into(),
                format!("Today's current date/time is `{}`", chrono::Utc::now()),
                format!("Complete widget JSON Schema: {schema}"),
                concat!(
                    "When an interactive control would help the user, you may include a widget in your response. ",
                    "Never generate a widget containing only text. Use plain text for stories, explanations, summaries, and other non-interactive answers. ",
                    "For example, a plain-text summary could be: The story follows a hero on a journey. ",
                    "Write it as <widget> followed by a JSON object and </widget>, without a Markdown code fence. ",
                    "The object must have a body array of elements. ",
                    "For example: <widget>{\"body\":[{\"type\":\"text\",\"text\":\"Choose an option\"},",
                    "{\"type\":\"button\",\"text\":\"Continue\",\"action\":{\"type\":\"send\",\"content\":\"Continue\"}}]}</widget>. ",
                    "For a form, use inputs with an id and label, and a submit action: ",
                    "<widget>{\"body\":[{\"type\":\"form\",\"body\":[",
                    "{\"type\":\"text_input\",\"id\":\"name\",\"label\":\"Name\",\"required\":true},",
                    "{\"type\":\"button\",\"text\":\"Submit\",\"action\":",
                    "{\"type\":\"submit\",\"action_id\":\"submit_name\",\"surface\":\"chat\"}}]}]}</widget>. ",
                    "Never use a widget with only a text body."
                )
                .into(),
            ]),
            chat: nim::chat::Chat {
                messages: history,
                documents,
                thinking,
                ..Default::default()
            },
            ..Default::default()
        })
        .await?;

    let content = assistant
        .body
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
