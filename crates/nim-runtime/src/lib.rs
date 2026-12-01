mod adapter;
mod models;
mod pipelines;
mod render;
mod tools;

pub use adapter::*;
use models::*;
pub use render::{render_document, render_message, render_message_text};
use tools::*;
pub use tools::{Tool, ToolContext};

pub use pipelines::{
    EmbeddingOptions, TextClassifyOptions, TextCompleteOptions, TextEmbedOptions, TextSplitOptions, TextSummarizeOptions,
};

#[cfg(feature = "audio")]
pub use pipelines::{AudioCaptionsOptions, AudioClassifyOptions, AudioSynthesizeOptions, AudioTranscribeOptions};

#[cfg(feature = "vision")]
pub use pipelines::{ImageCaptionsOptions, ImageClassifyOptions};

use nim_ai::DataSource;

pub struct Runtime {
    tools: ToolRegistry,
    models: ModelRegistry,
    signals: std::sync::Arc<nim_signals::Client>,
    postgres: std::sync::Arc<nim_store::PgPool>,
    data_source: std::sync::Arc<dyn DataSource>,
    adapters: AdapterRegistry,
}

impl Runtime {
    pub fn pipelines(&self) -> pipelines::Pipelines<'_> {
        let context = Context {
            tools: &self.tools,
            models: &self.models,
            postgres: &self.postgres,
            signals: &self.signals,
            data_source: self.data_source.as_ref(),
            adapters: &self.adapters,
        };
        pipelines::Pipelines::new(context)
    }
}

#[derive(Copy, Clone)]
pub struct Context<'a> {
    tools: &'a ToolRegistry,
    models: &'a ModelRegistry,
    postgres: &'a nim_store::PgPool,
    signals: &'a nim_signals::Client,
    data_source: &'a dyn DataSource,
    adapters: &'a AdapterRegistry,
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

    pub fn adapters(&self) -> &AdapterRegistry {
        self.adapters
    }

    pub fn services(&self) -> nim_state::Services<'a> {
        nim_state::Services::new(self.postgres)
    }

    pub fn pipelines(&self) -> pipelines::Pipelines<'a> {
        pipelines::Pipelines::new(*self)
    }

    pub async fn load<'b>(&self, id: &nim_ai::ModelId) -> nim_error::Result<ModelContext<'b>>
    where
        'a: 'b,
    {
        ModelContext::load(id, *self).await
    }

    pub async fn call<T: serde::Serialize>(&self, name: &str, args: T) -> nim_error::Result<nim_chat::ChatMessageContent> {
        self.tools.call(self, name, args).await
    }
}

pub struct Builder {
    tools: ToolRegistry,
    signals: Option<std::sync::Arc<nim_signals::Client>>,
    postgres: Option<std::sync::Arc<nim_store::PgPool>>,
    data_source: std::sync::Arc<dyn DataSource>,
    adapters: AdapterRegistry,
}

impl Builder {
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

    pub fn data_source<T: nim_ai::DataSource + 'static>(mut self, source: T) -> Self {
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
