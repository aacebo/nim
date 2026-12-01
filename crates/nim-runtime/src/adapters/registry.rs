use std::sync::Mutex;

use crate::{Adapter, AdapterErased};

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
