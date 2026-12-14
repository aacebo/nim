use axum::response::IntoResponse;

use crate::http::HttpContext;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Params {
    pub chat_id: nim::state::ChatId,
    pub message_id: nim::state::MessageId,
}

pub async fn route(ctx: HttpContext, params: axum::extract::Path<Params>) -> nim::error::Result<impl IntoResponse> {
    let message = ctx.services().messages().find_by_id(params.message_id).await?;

    if message.chat_id != params.chat_id
        || !matches!(&message.content, nim::chat::ChatMessage::Agent(agent) if agent.tool_calls.is_empty())
    {
        return Ok(axum::http::StatusCode::NOT_FOUND);
    }

    let Some(request_id) = message.reply_to_id else {
        return Ok(axum::http::StatusCode::NOT_FOUND);
    };

    let request = ctx.services().messages().find_by_id(request_id).await?;

    if request.chat_id != params.chat_id || !matches!(request.content, nim::chat::ChatMessage::User(_)) {
        return Ok(axum::http::StatusCode::NOT_FOUND);
    }

    let Some(task) = ctx.services().tasks().claim_message_retry(message.id, request.id).await? else {
        return Ok(axum::http::StatusCode::CONFLICT);
    };

    let publish = async {
        let response = ctx.services().messages().find_by_id(message.id).await?;

        ctx.signals().publish("nim.message.response.retry", response).await
    }
    .await;

    if let Err(error) = publish {
        ctx.services().tasks().delete(task.id).await?;
        return Err(error);
    }

    Ok(axum::http::StatusCode::ACCEPTED)
}
