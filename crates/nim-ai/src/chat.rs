use nim_chat::Chat;

use crate::Model;

pub type CompletionStream =
    std::pin::Pin<Box<dyn futures_util::Stream<Item = nim_error::Result<nim_chat::ChatMessageEvent>> + Send>>;

pub trait StreamComplete: Send + Sync {
    fn stream_complete(self: std::sync::Arc<Self>, model: Model, chat: Chat) -> CompletionStream;
}

pub trait Complete: Send + Sync {
    fn complete<'a>(
        &'a self,
        model: &'a Model,
        chat: Chat,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::Response<nim_chat::ChatAgentMessage>>> + Send + 'a>>;
}
