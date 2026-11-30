mod models;
mod tools;

use models::*;
use tools::*;
pub use tools::{Tool, ToolContext};

use nim_ai::resources::DataSource;

pub struct Runtime {
    tools: Tools,
    models: Models,
    data_source: std::sync::Arc<dyn DataSource>,
}

pub struct RuntimeBuilder {
    tools: tools::Tools,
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

#[derive(Copy, Clone)]
pub struct Context<'a> {
    context: &'a nim_ai::Context<'a>,
    runtime: &'a Runtime,
}

impl<'a> Context<'a> {
    pub fn tools(&self) -> &Tools {
        &self.runtime.tools
    }

    pub fn models(&self) -> &Models {
        &self.runtime.models
    }

    pub fn data_source(&self) -> &dyn DataSource {
        self.runtime.data_source.as_ref()
    }
}

impl<'a> std::ops::Deref for Context<'a> {
    type Target = nim_ai::Context<'a>;

    fn deref(&self) -> &Self::Target {
        self.context
    }
}
