use nim_chat::Chat;

use crate::Context;

pub trait Complete: Send + Sync {
    fn complete<'a>(
        &'a self,
        ctx: &'a Context<'_>,
        chat: Chat,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::Response<nim_chat::ChatAgentMessage>>> + Send + 'a>>;
}
