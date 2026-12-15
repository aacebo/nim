mod adapter;
mod contexts;
mod pipelines;
mod registry;
mod routines;
mod tool;
pub mod tools;
mod transform;

pub use adapter::*;
pub use contexts::*;
pub use pipelines::*;
pub use registry::*;
pub use routines::*;
pub use tool::*;
pub use transform::*;

#[cfg(feature = "audio")]
pub use pipelines::{AudioCaptionsOptions, AudioClassifyOptions, AudioSynthesizeOptions, AudioTranscribeOptions};

#[cfg(feature = "vision")]
pub use pipelines::{ImageCaptionsOptions, ImageClassifyOptions};

use nim_ai::DataSource;

pub struct Runtime {
    tools: std::sync::Arc<ToolRegistry>,
    models: std::sync::Arc<ModelRegistry>,
    adapters: std::sync::Arc<AdapterRegistry>,
    mcp: std::sync::Arc<nim_mcp::McpClientRegistry>,
    signals: std::sync::Arc<nim_signals::Client>,
    postgres: std::sync::Arc<nim_store::PgPool>,
    data_source: std::sync::Arc<dyn DataSource>,
    search: Option<std::sync::Arc<dyn nim_search::Search>>,
    http: Option<reqwest::Client>,
}

impl Runtime {
    pub fn pipelines(&self) -> nim_error::Result<Pipelines> {
        Ok(Pipelines::new(Context::from_runtime(self)?))
    }

    pub fn routines(&self) -> nim_error::Result<Routines> {
        Ok(Routines::new(Context::from_runtime(self)?))
    }

    pub async fn tools(&self) -> nim_error::Result<Vec<nim_chat::Tool>> {
        self.tools.list(&self.context()?).await
    }

    pub fn context(&self) -> nim_error::Result<Context> {
        Context::from_runtime(self)
    }
}

pub struct Builder {
    tools: ToolRegistry,
    adapters: AdapterRegistry,
    mcp: nim_mcp::McpClientRegistry,
    signals: Option<std::sync::Arc<nim_signals::Client>>,
    postgres: Option<std::sync::Arc<nim_store::PgPool>>,
    data_source: std::sync::Arc<dyn DataSource>,
    search: Option<std::sync::Arc<dyn nim_search::Search>>,
    http: Option<reqwest::Client>,
}

impl Builder {
    pub fn new() -> Self {
        Self {
            tools: Default::default(),
            adapters: Default::default(),
            mcp: Default::default(),
            signals: None,
            postgres: None,
            data_source: std::sync::Arc::new(nim_io::DefaultDataSource),
            search: None,
            http: None,
        }
    }

    pub fn tools<T: ToolProvider + 'static>(mut self, name: &'static str, provider: T) -> nim_error::Result<Self> {
        self.tools.register(name, provider)?;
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

    pub fn search<T: nim_search::Search + 'static>(mut self, search: T) -> Self {
        self.search = Some(std::sync::Arc::new(search));
        self
    }

    pub fn http(mut self, client: reqwest::Client) -> Self {
        self.http = Some(client);
        self
    }

    pub fn adapter<T: Adapter + 'static>(mut self, adapter: T) -> nim_error::Result<Self> {
        self.adapters.register(adapter)?;
        Ok(self)
    }

    pub async fn mcp(mut self, entries: impl IntoIterator<Item = (String, nim_mcp::McpServerConfig)>) -> nim_error::Result<Self> {
        self.mcp = nim_mcp::McpClientRegistry::load(entries).await?;
        Ok(self)
    }

    pub fn builtin(mut self) -> nim_error::Result<Self> {
        self.tools.register("web", tools::WebToolProvider)?;
        self.tools.register("mcp", tools::McpToolProvider)?;
        Ok(self.search(nim_search::SearXNG::new("http://localhost:8080")?))
    }

    pub fn try_build(self) -> nim_error::Result<Runtime> {
        Ok(Runtime {
            tools: std::sync::Arc::new(self.tools),
            models: Default::default(),
            adapters: std::sync::Arc::new(self.adapters),
            data_source: self.data_source,
            search: self.search,
            mcp: std::sync::Arc::new(self.mcp),
            http: self.http,
            signals: self
                .signals
                .ok_or_else(|| nim_error::Diagnostic::message("signal client is required"))?,
            postgres: self
                .postgres
                .ok_or_else(|| nim_error::Diagnostic::message("postgres database is required"))?,
        })
    }
}
