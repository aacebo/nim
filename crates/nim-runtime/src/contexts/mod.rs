mod chat;
mod model;

pub use chat::*;
pub use model::*;

use crate::{AdapterRegistry, ModelRegistry, Pipelines, Runtime, ToolRegistry};

#[derive(Clone)]
pub struct Context {
    tools: std::sync::Arc<ToolRegistry>,
    models: std::sync::Arc<ModelRegistry>,
    adapters: std::sync::Arc<AdapterRegistry>,
    postgres: std::sync::Arc<nim_store::PgPool>,
    mcp: std::sync::Arc<nim_mcp::McpClientRegistry>,
    signals: std::sync::Arc<nim_signals::Client>,
    data_source: std::sync::Arc<dyn nim_ai::DataSource>,
    search: Option<std::sync::Arc<dyn nim_search::Search>>,
    http: reqwest::Client,
}

impl Context {
    pub(crate) fn from_runtime(runtime: &Runtime) -> nim_error::Result<Self> {
        Ok(Self {
            tools: runtime.tools.clone(),
            models: runtime.models.clone(),
            adapters: runtime.adapters.clone(),
            postgres: runtime.postgres.clone(),
            mcp: runtime.mcp.clone(),
            signals: runtime.signals.clone(),
            data_source: runtime.data_source.clone(),
            search: runtime.search.clone(),
            http: runtime
                .http
                .clone()
                .unwrap_or(reqwest::Client::builder().user_agent("Nim/0.0.0").build()?),
        })
    }

    pub fn adapters(&self) -> &AdapterRegistry {
        &self.adapters
    }

    pub fn models(&self) -> &ModelRegistry {
        &self.models
    }

    pub fn mcp(&self) -> &nim_mcp::McpClientRegistry {
        &self.mcp
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub fn signals(&self) -> &nim_signals::Client {
        &self.signals
    }

    pub fn data_source(&self) -> &dyn nim_ai::DataSource {
        self.data_source.as_ref()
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

impl nim_search::Search for Context {
    fn search<'a>(
        &'a self,
        mut q: nim_search::Query,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_search::QueryResponse>> + Send + 'a>> {
        Box::pin(async move {
            let Some(client) = &self.search else {
                return Err(nim_error::Diagnostic::message("search client not configured in runtime"));
            };

            if !q.categories.contains(&nim_search::Category::General) {
                q.categories.push(nim_search::Category::General);
            }

            client.search(q).await
        })
    }
}
