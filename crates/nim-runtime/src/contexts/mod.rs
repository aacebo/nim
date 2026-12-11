mod chat;
mod model;

pub use chat::*;
pub use model::*;

use crate::{AdapterRegistry, ModelRegistry, Pipelines, Runtime, ToolRegistry};

#[derive(Clone)]
pub struct Context {
    tools: std::sync::Arc<ToolRegistry>,
    models: std::sync::Arc<ModelRegistry>,
    postgres: std::sync::Arc<nim_store::PgPool>,
    mcp: std::sync::Arc<nim_mcp::McpClientRegistry>,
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
            mcp: runtime.mcp.clone(),
            signals: runtime.signals.clone(),
            data_source: runtime.data_source.clone(),
            adapters: runtime.adapters.clone(),
        }
    }

    pub fn models(&self) -> &ModelRegistry {
        &self.models
    }

    pub fn mcp(&self) -> &nim_mcp::McpClientRegistry {
        &self.mcp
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
}
