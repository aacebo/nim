mod context;
pub mod tools;

pub use context::*;

use nim_ai::resources::DataSource;

pub struct Runtime {
    tools: tools::ToolRuntime,

    #[allow(unused)]
    data_source: std::sync::Arc<dyn DataSource>,
}

impl Runtime {
    pub fn tools(&mut self) -> &tools::ToolRuntime {
        &self.tools
    }
}

pub struct RuntimeBuilder {
    tools: tools::ToolRuntime,
    data_source: std::sync::Arc<dyn DataSource>,
}

impl RuntimeBuilder {
    pub fn new() -> Self {
        Self {
            tools: Default::default(),
            data_source: std::sync::Arc::new(nim_io::fs::FileSystem::default()),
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
            data_source: self.data_source,
        }
    }
}
