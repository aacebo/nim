mod adapter;
mod models;
mod tools;

pub use adapter::*;
use models::*;
use tools::*;
pub use tools::{Tool, ToolContext};

use nim_ai::resources::DataSource;

pub struct Runtime {
    tools: ToolRegistry,
    models: ModelRegistry,
    signals: std::sync::Arc<nim_signals::Client>,
    postgres: std::sync::Arc<nim_store::PgPool>,
    data_source: std::sync::Arc<dyn DataSource>,
    adapters: AdapterRegistry,
}

pub struct Context<'a> {
    tools: &'a ToolRegistry,
    models: &'a ModelRegistry,
    signals: &'a nim_signals::Client,
    data_source: &'a dyn DataSource,
    adapters: &'a AdapterRegistry,

    context: nim_ai::Context<'a>,
    services: nim_state::Services<'a>,
    pipelines: nim_pipelines::Pipelines<'a>,
}

impl<'a> Context<'a> {
    pub fn models(&self) -> &ModelRegistry {
        self.models
    }

    pub fn signals(&self) -> &nim_signals::Client {
        self.signals
    }

    pub fn data_source(&self) -> &dyn DataSource {
        self.data_source
    }

    pub fn services(&self) -> &nim_state::Services<'a> {
        &self.services
    }

    pub fn pipelines(&self) -> &nim_pipelines::Pipelines<'a> {
        &self.pipelines
    }

    pub async fn call<T: serde::Serialize>(&self, name: &str, args: T) -> nim_error::Result<nim_chat::ChatMessageContent> {
        self.tools.call(self, name, args).await
    }
}

impl<'a> std::ops::Deref for Context<'a> {
    type Target = nim_ai::Context<'a>;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}

pub struct RuntimeBuilder {
    tools: ToolRegistry,
    signals: Option<std::sync::Arc<nim_signals::Client>>,
    postgres: Option<std::sync::Arc<nim_store::PgPool>>,
    data_source: std::sync::Arc<dyn DataSource>,
    adapters: AdapterRegistry,
}

impl RuntimeBuilder {
    pub fn new() -> Self {
        Self {
            tools: Default::default(),
            signals: None,
            postgres: None,
            data_source: std::sync::Arc::new(nim_io::DefaultDataSource),
            adapters: Default::default(),
        }
    }

    pub fn tool<T: tools::Tool + 'static>(mut self, tool: T) -> nim_error::Result<Self> {
        self.tools.register(tool)?;
        Ok(self)
    }

    pub fn signals(mut self, client: std::sync::Arc<nim_signals::Client>) -> Self {
        self.signals = Some(client);
        self
    }

    pub fn postgres(mut self, postgres: std::sync::Arc<nim_store::PgPool>) -> Self {
        self.postgres = Some(postgres);
        self
    }

    pub fn data_source<T: nim_ai::resources::DataSource + 'static>(mut self, source: T) -> Self {
        self.data_source = std::sync::Arc::new(source);
        self
    }

    pub fn adapter<T: Adapter + 'static>(mut self, adapter: T) -> nim_error::Result<Self> {
        self.adapters.register(adapter)?;
        Ok(self)
    }

    pub fn try_build(self) -> nim_error::Result<Runtime> {
        Ok(Runtime {
            tools: self.tools,
            models: Default::default(),
            signals: self
                .signals
                .ok_or_else(|| nim_error::Diagnostic::message("signal client is required"))?,
            postgres: self
                .postgres
                .ok_or_else(|| nim_error::Diagnostic::message("postgres database is required"))?,
            data_source: self.data_source,
            adapters: self.adapters,
        })
    }
}
