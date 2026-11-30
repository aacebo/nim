use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use nim_ai::models::ModelId;

pub struct Cache<T: ?Sized> {
    entries: RwLock<HashMap<ModelId, Arc<T>>>,
}

impl<T: ?Sized> Cache<T> {
    pub fn new() -> Self {
        Self {
            entries: RwLock::new(HashMap::new()),
        }
    }

    #[allow(unused)]
    pub fn len(&self) -> usize {
        self.entries.read().map(|entries| entries.len()).unwrap_or(0)
    }

    #[allow(unused)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub async fn get_or_build<F>(&self, id: &ModelId, build: F) -> nim_error::Result<Arc<T>>
    where
        F: Future<Output = nim_error::Result<Arc<T>>>,
    {
        if let Ok(entries) = self.entries.read()
            && let Some(entry) = entries.get(id)
        {
            return Ok(entry.clone());
        }

        let entry = build.await?;

        match self.entries.write() {
            Ok(mut entries) => Ok(entries.entry(id.clone()).or_insert(entry).clone()),
            Err(_) => Ok(entry),
        }
    }
}

impl<T: ?Sized> Default for Cache<T> {
    fn default() -> Self {
        Self::new()
    }
}
