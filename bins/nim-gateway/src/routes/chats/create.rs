use axum::response::IntoResponse;

use crate::{extract, http::HttpContext};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, serde_valid::Validate)]
pub struct Body {
    #[validate]
    pub content: nim::chat::ChatMessageContent,

    #[serde(default)]
    pub artifacts: Vec<nim::state::ArtifactId>,
}

pub async fn route(ctx: HttpContext, body: extract::Json<Body>) -> nim::error::Result<impl axum::response::IntoResponse> {
    let chat = ctx.services().chats().create().await?;
    let message = ctx
        .services()
        .messages()
        .create(nim::state::MessageCreate {
            chat_id: chat.id,
            reply_to_id: None,
            content: nim::chat::ChatUserMessage {
                name: None,
                content: match &body.content {
                    nim::chat::ChatMessageContent::String(text) => text.parse()?,
                    content => content.clone(),
                },
                extra: Default::default(),
            }
            .into(),
            artifacts: body.artifacts.clone(),
        })
        .await?;

    ctx.signals().publish("nim.chat.created", chat).await?;
    ctx.signals().publish("nim.message.created", message.clone()).await?;
    Ok((axum::http::StatusCode::CREATED, axum::Json(message)).into_response())
}
