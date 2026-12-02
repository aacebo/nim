use nim_ai::ModelId;
use nim_chat::*;
use nim_error::Diagnostic;

use crate::Context;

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

    pub async fn call(&self, tool_call: &nim_chat::ToolCall) -> nim_error::Result<nim_chat::ChatMessageContent> {
        let tool = self.tools.get(&tool_call.name)?;
        let out = tool.call(self, serde_json::Value::Object(tool_call.args.clone())).await?;
        self.notify_tool_call(tool_call).await?;
        Ok(out)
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

impl std::ops::Deref for ModelContext {
    type Target = Context;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
