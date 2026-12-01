mod models;
mod tools;

use models::*;
use tools::*;
pub use tools::{Tool, ToolContext};

use nim_ai::resources::DataSource;

pub struct Runtime {
    tools: ToolRegistry,
    models: ModelRegistry,
    data_source: std::sync::Arc<dyn DataSource>,
}

#[derive(Copy, Clone)]
pub struct Context<'a> {
    context: &'a nim_ai::Context<'a>,
    runtime: &'a Runtime,
}

impl<'a> Context<'a> {
    pub fn models(&self) -> &ModelRegistry {
        &self.runtime.models
    }

    pub fn data_source(&self) -> &dyn DataSource {
        self.runtime.data_source.as_ref()
    }

    pub async fn call<T: serde::Serialize>(&self, name: &str, args: T) -> nim_error::Result<nim_chat::ChatMessageContent> {
        self.runtime.tools.call(self, name, args).await
    }
}

impl<'a> std::ops::Deref for Context<'a> {
    type Target = nim_ai::Context<'a>;

    fn deref(&self) -> &Self::Target {
        self.context
    }
}

pub struct RuntimeBuilder {
    tools: ToolRegistry,
    data_source: std::sync::Arc<dyn DataSource>,
}

impl RuntimeBuilder {
    pub fn new() -> Self {
        Self {
            tools: Default::default(),
            data_source: std::sync::Arc::new(nim_io::DefaultDataSource),
        }
    }

    pub fn tool<T: tools::Tool + 'static>(mut self, tool: T) -> nim_error::Result<Self> {
        self.tools.register(tool)?;
        Ok(self)
    }

    pub fn data_source<T: nim_ai::resources::DataSource + 'static>(mut self, source: T) -> Self {
        self.data_source = std::sync::Arc::new(source);
        self
    }

    pub fn build(self) -> Runtime {
        Runtime {
            tools: self.tools,
            models: Default::default(),
            data_source: self.data_source,
        }
    }
}
