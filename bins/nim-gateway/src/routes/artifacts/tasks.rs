use serde_valid::Validate;

use crate::http::HttpContext;

#[derive(serde::Deserialize)]
pub struct Params {
    artifact_id: nim::state::ArtifactId,
}

#[derive(serde::Deserialize, serde_valid::Validate)]
pub struct Query {
    cursor: Option<nim::state::Cursor>,
    direction: Option<nim::state::Direction>,
    #[validate(minimum = 1)]
    #[validate(maximum = 500)]
    #[serde(default = "default_limit")]
    limit: usize,
}

pub async fn route(
    ctx: HttpContext,
    axum::extract::Path(params): axum::extract::Path<Params>,
    axum::extract::Query(query): axum::extract::Query<Query>,
) -> nim::error::Result<axum::Json<nim::state::PageResponse<nim::state::Task>>> {
    query.validate()?;
    ctx.services().artifacts().find_by_id(params.artifact_id).await?;
    let tasks = ctx
        .services()
        .tasks()
        .find_by_artifact_id(
            params.artifact_id,
            nim::state::Page {
                cursor: query.cursor,
                direction: query.direction.unwrap_or_default(),
                limit: query.limit,
            },
        )
        .await?;
    Ok(axum::Json(tasks))
}

fn default_limit() -> usize {
    10
}
