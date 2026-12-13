use axum::response::IntoResponse;

use crate::http::HttpContext;

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Params {
    pub chat_id: nim::state::ChatId,
    pub message_id: nim::state::MessageId,
}

pub async fn route(ctx: HttpContext, params: axum::extract::Path<Params>) -> nim::error::Result<impl IntoResponse> {
    let message = ctx.services().messages().find_by_id(params.message_id).await?;

    if message.chat_id != params.chat_id || !matches!(message.content, nim::chat::ChatMessage::User(_)) {
        return Ok(axum::http::StatusCode::NOT_FOUND);
    }

    let messages = ctx
        .services()
        .messages()
        .find_by_chat_id(
            params.chat_id,
            nim::state::Page {
                cursor: None,
                direction: nim::state::Direction::Desc,
                limit: 100,
            },
        )
        .await?;
    let latest = messages
        .data
        .iter()
        .find(|item| matches!(item.content, nim::chat::ChatMessage::User(_)));

    if latest.is_none_or(|item| item.id != message.id)
        || messages.data.iter().any(|item| {
            item.reply_to_id == Some(message.id)
                && matches!(&item.content, nim::chat::ChatMessage::Agent(agent) if agent.content.is_some() && agent.tool_calls.is_empty())
        })
    {
        return Ok(axum::http::StatusCode::CONFLICT);
    }

    ctx.signals().publish("nim.message.response.retry", message).await?;
    Ok(axum::http::StatusCode::ACCEPTED)
}
