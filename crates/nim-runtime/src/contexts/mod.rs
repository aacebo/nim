mod model;

pub use model::*;

use crate::{AdapterRegistry, ModelRegistry, Pipelines, Runtime, ToolRegistry};

#[derive(Copy, Clone)]
pub struct Context<'a> {
    tools: &'a ToolRegistry,
    models: &'a ModelRegistry,
    postgres: &'a nim_store::PgPool,
    signals: &'a nim_signals::Client,
    data_source: &'a dyn nim_ai::DataSource,
    adapters: &'a AdapterRegistry,
}

impl<'a> Context<'a> {
    pub(crate) fn from_runtime(runtime: &'a Runtime) -> Self {
        Self {
            tools: &runtime.tools,
            models: &runtime.models,
            postgres: &runtime.postgres,
            signals: &runtime.signals,
            data_source: runtime.data_source.as_ref(),
            adapters: &runtime.adapters,
        }
    }

    pub fn models(&self) -> &ModelRegistry {
        self.models
    }

    pub fn signals(&self) -> &nim_signals::Client {
        self.signals
    }

    pub fn data_source(&self) -> &dyn nim_ai::DataSource {
        self.data_source
    }

    pub fn adapters(&self) -> &AdapterRegistry {
        self.adapters
    }

    pub fn services(&self) -> nim_state::Services<'a> {
        nim_state::Services::new(self.postgres)
    }

    pub fn pipelines(&self) -> Pipelines<'a> {
        Pipelines::new(*self)
    }

    pub async fn load<'b>(&self, id: &nim_ai::ModelId) -> nim_error::Result<ModelContext<'b>>
    where
        'a: 'b,
    {
        ModelContext::load(id, *self).await
    }
}
