mod model;

pub use model::*;

use nim_chat::*;
use nim_error::Diagnostic;

use crate::{AdapterRegistry, ModelRegistry, Pipelines, Runtime, ToolRegistry};

#[derive(Clone)]
pub struct Context {
    tools: std::sync::Arc<ToolRegistry>,
    models: std::sync::Arc<ModelRegistry>,
    postgres: std::sync::Arc<nim_store::PgPool>,
    signals: std::sync::Arc<nim_signals::Client>,
    data_source: std::sync::Arc<dyn nim_ai::DataSource>,
    adapters: std::sync::Arc<AdapterRegistry>,
}

impl Context {
    pub(crate) fn from_runtime(runtime: &Runtime) -> Self {
        Self {
            tools: runtime.tools.clone(),
            models: runtime.models.clone(),
            postgres: runtime.postgres.clone(),
            signals: runtime.signals.clone(),
            data_source: runtime.data_source.clone(),
            adapters: runtime.adapters.clone(),
        }
    }

    pub fn models(&self) -> &ModelRegistry {
        &self.models
    }

    pub fn signals(&self) -> &nim_signals::Client {
        &self.signals
    }

    pub fn data_source(&self) -> &dyn nim_ai::DataSource {
        self.data_source.as_ref()
    }

    pub fn adapters(&self) -> &AdapterRegistry {
        &self.adapters
    }

    pub fn services(&self) -> nim_state::Services<'_> {
        nim_state::Services::new(&self.postgres)
    }

    pub fn pipelines(&self) -> Pipelines {
        Pipelines::new(self.clone())
    }

    pub async fn load(&self, id: &nim_ai::ModelId) -> nim_error::Result<ModelContext> {
        ModelContext::load(id, self.clone()).await
    }

    pub async fn call(&self, tool_call: &nim_chat::ToolCall) -> nim_error::Result<nim_chat::ChatMessageContent> {
        let tool = self.tools.get(&tool_call.name)?;
        let out = tool.call(self, serde_json::Value::Object(tool_call.args.clone())).await?;
        self.notify_tool_call(tool_call).await?;
        Ok(out)
    }
}

impl Context {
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
