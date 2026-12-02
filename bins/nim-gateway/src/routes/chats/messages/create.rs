use axum::response::IntoResponse;

use crate::extract;
use crate::http::HttpContext;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Params {
    pub chat_id: nim::state::ChatId,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, serde_valid::Validate)]
pub struct Body {
    #[serde(default)]
    pub reply_to_id: Option<nim::state::MessageId>,

    #[validate]
    pub content: nim::chat::ChatMessageContent,

    #[serde(default)]
    pub artifacts: Vec<nim::state::ArtifactId>,
}

pub async fn route(
    ctx: HttpContext,
    params: axum::extract::Path<Params>,
    body: extract::Json<Body>,
) -> nim::error::Result<impl axum::response::IntoResponse> {
    let chat = ctx.services().chats().find_by_id(params.chat_id).await?;

    if let Some(id) = body.reply_to_id {
        let parent = ctx.services().messages().find_by_id(id).await?;

        if parent.chat_id != chat.id {
            return Err(nim::error::Diagnostic::message("reply message belongs to another chat"));
        }
    }

    let message = ctx
        .services()
        .messages()
        .create(nim::state::MessageCreate {
            chat_id: chat.id,
            reply_to_id: body.reply_to_id,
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

    ctx.signals().publish("nim.message.created", message.clone()).await?;
    Ok((axum::http::StatusCode::CREATED, axum::Json(message)).into_response())
}
