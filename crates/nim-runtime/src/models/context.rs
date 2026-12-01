use nim_ai::ModelId;
use nim_chat::*;
use nim_error::Diagnostic;

use crate::Context;

pub struct ModelContext<'a> {
    model: std::sync::Arc<nim_ai::Model>,
    context: Context<'a>,
}

impl<'a> ModelContext<'a> {
    pub async fn load(id: &ModelId, context: Context<'a>) -> nim_error::Result<Self> {
        let model = context
            .models()
            .get_or_build(id, nim_models::load(id, context.data_source))
            .await?;

        Ok(Self { model, context })
    }

    pub fn model(&self) -> &nim_ai::Model {
        &self.model
    }

    pub async fn call<T: serde::Serialize>(&self, name: &str, args: T) -> nim_error::Result<nim_chat::ChatMessageContent> {
        let tool = self.tools.get(name)?;
        tool.call(self, serde_json::to_value(args)?).await
    }
}

impl<'a> ModelContext<'a> {
    pub async fn notify_load(&self) -> nim_error::Result<()> {
        self.adapters.for_each(async |adapter| adapter.on_load(self).await).await
    }

    pub async fn notify_call(&self) -> nim_error::Result<()> {
        self.adapters.for_each(async |adapter| adapter.on_call(self).await).await
    }

    pub async fn notify_error(&self, error: &Diagnostic) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_error(self, error).await)
            .await
    }

    pub async fn notify_message(&self, message: &ChatMessage) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_message(self, message).await)
            .await
    }

    pub async fn notify_user_message(&self, message: &ChatUserMessage) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_user_message(self, message).await)
            .await
    }

    pub async fn notify_agent_message(&self, message: &ChatAgentMessage) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_agent_message(self, message).await)
            .await
    }

    pub async fn notify_tool_message(&self, message: &ChatToolMessage) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_tool_message(self, message).await)
            .await
    }

    pub async fn notify_tool_call(&self, call: &ToolCall) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_tool_call(self, call).await)
            .await
    }
}

impl<'a> std::ops::Deref for ModelContext<'a> {
    type Target = Context<'a>;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
