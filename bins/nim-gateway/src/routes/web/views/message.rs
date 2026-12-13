use askama::Template;

#[derive(Template)]
#[template(path = "message/message.html")]
pub struct MessageView {
    pub message: nim::state::Message,
    pub annotations: Vec<nim::state::MessageAnnotation>,
    pub tasks: Vec<serde_json::Value>,
}

#[derive(serde::Deserialize)]
pub struct Params {
    pub message_id: nim::state::MessageId,
}

pub async fn route(
    ctx: crate::http::HttpContext,
    params: axum::extract::Path<Params>,
) -> nim::error::Result<impl axum::response::IntoResponse> {
    use nim::error::IntoDiagnostic;

    let message = ctx.services().messages().find_by_id(params.message_id).await?;
    let mut linked = ctx.services().tasks().find_by_message_id(message.id).await?;
    linked.sort_by_key(|task| (task.created_at, task.id));
    let mut tasks = Vec::with_capacity(linked.len());

    for task in linked {
        let event_count = ctx.services().tasks().count_events(task.id).await?;
        tasks.push(serde_json::json!({"task": task, "event_count": event_count}));
    }

    let view = MessageView {
        annotations: ctx.services().messages().find_annotations(message.id).await?,
        tasks,
        message,
    };

    let body = view.render().map_err(|error| error.into_diagnostic())?;
    Ok(([(axum::http::header::CACHE_CONTROL, "no-store")], axum::response::Html(body)))
}
