use askama::Template;

#[derive(Template)]
#[template(path = "artifact/artifact.html")]
pub struct ArtifactView {
    pub artifact: nim::state::Artifact,
    pub annotations: Vec<nim::state::ArtifactAnnotation>,
    pub tasks: Vec<serde_json::Value>,
}

#[derive(serde::Deserialize)]
pub struct Params {
    pub artifact_id: nim::state::ArtifactId,
}

pub async fn route(
    ctx: crate::http::HttpContext,
    params: axum::extract::Path<Params>,
) -> nim::error::Result<impl axum::response::IntoResponse> {
    use nim::error::IntoDiagnostic;

    let artifact = ctx.services().artifacts().find_by_id(params.artifact_id).await?;
    let mut linked = ctx.services().tasks().find_by_artifact_id(artifact.id).await?;
    linked.sort_by_key(|task| (task.created_at, task.id));
    let mut tasks = Vec::with_capacity(linked.len());

    for task in linked {
        let event_count = ctx.services().tasks().count_events(task.id).await?;
        tasks.push(serde_json::json!({"task": task, "event_count": event_count}));
    }

    let view = ArtifactView {
        annotations: ctx.services().artifacts().find_annotations(artifact.id).await?,
        tasks,
        artifact,
    };

    let body = view.render().map_err(|error| error.into_diagnostic())?;
    Ok(([(axum::http::header::CACHE_CONTROL, "no-store")], axum::response::Html(body)))
}
