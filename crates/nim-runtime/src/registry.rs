use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock},
};

use nim_ai::{Model, ModelId};

use crate::{Adapter, AdapterErased, Tool, ToolErased};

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
    entries: RwLock<HashMap<&'static str, Arc<dyn ToolErased>>>,
}

impl ToolRegistry {
    pub fn register<T: Tool + 'static>(&mut self, adapter: T) -> nim_error::Result<()> {
        let Ok(mut entries) = self.entries.write() else {
            return Err(nim_error::Diagnostic::message(
                "could not aquire write lock for tool registry",
            ));
        };

        if entries.contains_key(adapter.name()) {
            return Err(nim_error::Diagnostic::message(format!(
                "tool with name `{}` already registered",
                adapter.name()
            )));
        }

        entries.insert(adapter.name(), Arc::new(adapter));
        Ok(())
    }

    pub fn list(&self) -> nim_error::Result<Vec<nim_chat::Tool>> {
        let Ok(entries) = self.entries.read() else {
            return Err(nim_error::Diagnostic::message(
                "could not aquire write lock for tool registry",
            ));
        };

        Ok(entries
            .clone()
            .into_iter()
            .map(|(name, tool)| nim_chat::Tool {
                name: name.to_string(),
                description: Some(tool.description()),
                params: match tool.parameters() {
                    serde_json::Value::Object(v) => v,
                    _ => serde_json::Map::new(),
                },
            })
            .collect())
    }

    pub fn get(&self, name: &str) -> nim_error::Result<Arc<dyn ToolErased>> {
        let entries = self
            .entries
            .read()
            .map_err(|_| nim_error::Diagnostic::message("could not acquire read lock for tool registry"))?;

        entries
            .get(name)
            .cloned()
            .ok_or_else(|| nim_error::Diagnostic::message(format!("tool with name `{name}` not registered")))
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
