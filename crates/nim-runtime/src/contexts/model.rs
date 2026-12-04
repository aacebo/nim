use nim_ai::ModelId;
use nim_error::Diagnostic;

use crate::{ChatContext, Context};

#[derive(Clone)]
pub struct ModelContext {
    model: std::sync::Arc<nim_ai::Model>,
    context: Context,
}

impl ModelContext {
    pub async fn load(id: &ModelId, context: Context) -> nim_error::Result<Self> {
        let model = context
            .models()
            .get_or_build(id, nim_models::load(id, context.data_source.as_ref()))
            .await?;

        Ok(Self { model, context })
    }

    pub fn model(&self) -> &nim_ai::Model {
        &self.model
    }

    pub fn into_chat(self, task_id: nim_state::TaskId, message_id: nim_state::MessageId) -> ChatContext {
        ChatContext::from_context(task_id, message_id, self)
    }
}

impl ModelContext {
    pub async fn notify_load(&self) -> nim_error::Result<()> {
        self.adapters.for_each(async |adapter| adapter.on_load(self).await).await
    }

    pub async fn notify_call(&self) -> nim_error::Result<()> {
        self.adapters.for_each(async |adapter| adapter.on_call(self).await).await
    }

    pub async fn notify_error(&self, error: &std::sync::Arc<Diagnostic>) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_error(self, error).await)
            .await
    }
}

impl std::ops::Deref for ModelContext {
    type Target = Context;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
