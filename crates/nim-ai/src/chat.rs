use nim_chat::Chat;

use crate::Model;

pub trait Complete: Send + Sync {
    fn complete<'a>(
        &'a self,
        model: &'a Model,
        chat: Chat,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::Response<nim_chat::ChatAgentMessage>>> + Send + 'a>>;
}
