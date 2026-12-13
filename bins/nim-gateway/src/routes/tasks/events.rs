use axum::extract::{Path, Query};
use serde_valid::Validate;

use crate::http::HttpContext;

#[derive(serde::Deserialize)]
pub struct TaskParams {
    task_id: nim::state::TaskId,
}

#[derive(serde::Deserialize)]
pub struct GroupParams {
    task_id: nim::state::TaskId,
    first: nim::state::TaskEventId,
    last: nim::state::TaskEventId,
}

pub async fn groups(
    ctx: HttpContext,
    Path(params): Path<TaskParams>,
) -> nim::error::Result<axum::Json<Vec<nim::state::TaskEventEntry>>> {
    Ok(axum::Json(ctx.services().tasks().find_events(params.task_id).await?))
}

#[derive(serde::Deserialize, serde_valid::Validate)]
pub struct EventQuery {
    cursor: Option<nim::state::Cursor>,
    direction: Option<nim::state::Direction>,

    #[validate(minimum = 1)]
    #[validate(maximum = 500)]
    #[serde(default = "default_limit")]
    limit: usize,
}

pub async fn events(
    ctx: HttpContext,
    Path(params): Path<GroupParams>,
    Query(query): Query<EventQuery>,
) -> nim::error::Result<axum::Json<nim::state::PageResponse<nim::state::TaskEvent>>> {
    query.validate()?;
    Ok(axum::Json(
        ctx.services()
            .tasks()
            .find_event_group(
                params.task_id,
                params.first,
                params.last,
                nim::state::Page {
                    cursor: query.cursor,
                    direction: query.direction.unwrap_or(nim::state::Direction::Asc),
                    limit: query.limit,
                },
            )
            .await?,
    ))
}

fn default_limit() -> usize {
    50
}
