mod adapter;
mod contexts;
mod pipelines;
mod registry;
mod render;
mod tool;
pub mod tools;

pub use adapter::*;
pub use contexts::*;
pub use pipelines::*;
pub use registry::*;
pub use render::{render_document, render_message, render_message_text};
pub use tool::*;

#[cfg(feature = "audio")]
pub use pipelines::{AudioCaptionsOptions, AudioClassifyOptions, AudioSynthesizeOptions, AudioTranscribeOptions};

#[cfg(feature = "vision")]
pub use pipelines::{ImageCaptionsOptions, ImageClassifyOptions};

use nim_ai::DataSource;

pub struct Runtime {
    tools: std::sync::Arc<ToolRegistry>,
    models: std::sync::Arc<ModelRegistry>,
    adapters: std::sync::Arc<AdapterRegistry>,
    signals: std::sync::Arc<nim_signals::Client>,
    postgres: std::sync::Arc<nim_store::PgPool>,
    data_source: std::sync::Arc<dyn DataSource>,
}

impl Runtime {
    pub fn pipelines(&self) -> Pipelines {
        Pipelines::new(Context::from_runtime(self))
    }

    pub fn tools(&self) -> nim_error::Result<Vec<nim_chat::Tool>> {
        self.tools.list()
    }

    pub fn context(&self) -> Context {
        Context::from_runtime(self)
    }

    pub async fn call(
        &self,
        id: &nim_ai::ModelId,
        tool_call: &nim_chat::ToolCall,
    ) -> nim_error::Result<nim_chat::ChatMessageContent> {
        let ctx = Context::from_runtime(self).load(id).await?;
        ctx.call(tool_call).await
    }
}

pub struct Builder {
    tools: ToolRegistry,
    adapters: AdapterRegistry,
    signals: Option<std::sync::Arc<nim_signals::Client>>,
    postgres: Option<std::sync::Arc<nim_store::PgPool>>,
    data_source: std::sync::Arc<dyn DataSource>,
}

impl Builder {
    pub fn new() -> Self {
        Self {
            tools: Default::default(),
            adapters: Default::default(),
            signals: None,
            postgres: None,
            data_source: std::sync::Arc::new(nim_io::DefaultDataSource),
        }
    }

    pub fn tool<T: Tool + 'static>(mut self, tool: T) -> nim_error::Result<Self> {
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

    pub fn builtin(mut self) -> nim_error::Result<Self> {
        self.tools.register(tools::DateTime)?;
        Ok(self)
    }

    pub fn try_build(self) -> nim_error::Result<Runtime> {
        Ok(Runtime {
            tools: std::sync::Arc::new(self.tools),
            models: Default::default(),
            adapters: std::sync::Arc::new(self.adapters),
            data_source: self.data_source,
            signals: self
                .signals
                .ok_or_else(|| nim_error::Diagnostic::message("signal client is required"))?,
            postgres: self
                .postgres
                .ok_or_else(|| nim_error::Diagnostic::message("postgres database is required"))?,
        })
    }
}
