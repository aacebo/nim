use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};

use crate::{Tool, ToolErased};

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
