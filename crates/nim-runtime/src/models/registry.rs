use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};

use nim_ai::{Model, ModelId};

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
