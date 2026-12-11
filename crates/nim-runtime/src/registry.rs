use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock},
};

use nim_ai::{Model, ModelId};

use crate::{Adapter, AdapterErased, Context, ToolProvider};

#[doc(hidden)]
#[derive(Default)]
pub struct ModelRegistry {
    entries: RwLock<HashMap<ModelId, Arc<Model>>>,
}

impl ModelRegistry {
    pub async fn get_or_build<F>(&self, id: &ModelId, build: F) -> nim_error::Result<Arc<Model>>
    where
        F: Future<Output = nim_error::Result<Model>>,
    {
        if let Ok(entries) = self.entries.read()
            && let Some(entry) = entries.get(id)
        {
            return Ok(entry.clone());
        }

        let entry = Arc::new(build.await?);

        match self.entries.write() {
            Ok(mut entries) => Ok(entries.entry(id.clone()).or_insert(entry).clone()),
            Err(_) => Ok(entry),
        }
    }
}

#[doc(hidden)]
#[derive(Default)]
pub struct ToolRegistry {
    entries: RwLock<HashMap<&'static str, Arc<dyn ToolProvider>>>,
}

impl ToolRegistry {
    pub fn register<T: ToolProvider + 'static>(&mut self, name: &'static str, provider: T) -> nim_error::Result<()> {
        let Ok(mut entries) = self.entries.write() else {
            return Err(nim_error::Diagnostic::message(
                "could not aquire write lock for tool provider registry",
            ));
        };

        if entries.contains_key(name) {
            return Err(nim_error::Diagnostic::message(format!(
                "tool provider with name `{}` already registered",
                name
            )));
        }

        entries.insert(name, Arc::new(provider));
        Ok(())
    }

    pub fn list(&self, ctx: &Context) -> impl Future<Output = nim_error::Result<Vec<nim_chat::Tool>>> {
        let entries = self.entries.read().map(|v| v.clone()).unwrap_or_default();

        Box::pin(async move {
            let mut tools = Vec::new();

            for provider in entries.values() {
                let provider_tools = provider.list(ctx).await?;
                tools.extend(provider_tools);
            }

            Ok(tools)
        })
    }

    pub fn get(&self, ctx: &Context, name: &str) -> impl Future<Output = nim_error::Result<Arc<dyn ToolProvider>>> {
        let entries = self.entries.read().map(|v| v.clone()).unwrap_or_default();

        Box::pin(async move {
            for provider in entries.values() {
                if let Ok(exists) = provider.exists(ctx, name).await
                    && exists
                {
                    return Ok(provider.clone());
                }
            }

            Err(nim_error::Diagnostic::message(format!(
                "no provider match found for tool with name `{name}`"
            )))
        })
    }
}

#[doc(hidden)]
#[derive(Default)]
pub struct AdapterRegistry {
    entries: Mutex<Vec<std::sync::Arc<dyn AdapterErased>>>,
}

impl AdapterRegistry {
    pub fn register<T: Adapter + 'static>(&mut self, adapter: T) -> nim_error::Result<()> {
        let Ok(mut entries) = self.entries.lock() else {
            return Err(nim_error::Diagnostic::message(
                "could not aquire write lock for adapter registry",
            ));
        };

        entries.push(std::sync::Arc::new(adapter));
        Ok(())
    }

    pub async fn for_each<F>(&self, f: F) -> nim_error::Result<()>
    where
        F: AsyncFn(&dyn AdapterErased) -> nim_error::Result<()>,
    {
        let entries = {
            let Ok(entries) = self.entries.lock() else {
                return Err(nim_error::Diagnostic::message(
                    "could not aquire write lock for adapter registry",
                ));
            };

            entries.clone()
        };

        for entry in entries.iter() {
            f(entry.as_ref()).await?;
        }

        Ok(())
    }
}
