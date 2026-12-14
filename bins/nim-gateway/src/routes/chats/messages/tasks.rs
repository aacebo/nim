use axum::response::IntoResponse;
use serde_valid::Validate;

use crate::http::HttpContext;

#[derive(serde::Deserialize)]
pub struct Params {
    chat_id: nim::state::ChatId,
    message_id: nim::state::MessageId,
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
) -> nim::error::Result<impl IntoResponse> {
    query.validate()?;
    let message = ctx.services().messages().find_by_id(params.message_id).await?;

    if message.chat_id != params.chat_id {
        return Ok(axum::http::StatusCode::NOT_FOUND.into_response());
    }

    let tasks = ctx
        .services()
        .tasks()
        .find_by_message_id(
            message.id,
            nim::state::Page {
                cursor: query.cursor,
                direction: query.direction.unwrap_or_default(),
                limit: query.limit,
            },
        )
        .await?;

    Ok(axum::Json(tasks).into_response())
}

fn default_limit() -> usize {
    10
}
