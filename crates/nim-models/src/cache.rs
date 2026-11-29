use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use nim_ai::models::ModelRef;

/// The api key is fingerprinted rather than stored, so credentials never sit in a long-lived map
/// yet two callers with different keys still get separate clients.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    model: ModelRef,
    credential: u64,
}

impl Key {
    pub fn new(model: &ModelRef) -> Self {
        use std::hash::{Hash, Hasher};

        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let mut model = model.clone();

        match &mut model {
            ModelRef::Remote(remote) => remote.api_key.take().hash(&mut hasher),
            ModelRef::Local(_) => None::<String>.hash(&mut hasher),
        };

        Self {
            model,
            credential: hasher.finish(),
        }
    }
}

pub struct Cache<T: ?Sized> {
    entries: RwLock<HashMap<Key, Arc<T>>>,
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

    pub async fn get_or_build<F>(&self, key: Key, build: F) -> nim_error::Result<Arc<T>>
    where
        F: Future<Output = nim_error::Result<Arc<T>>>,
    {
        if let Ok(entries) = self.entries.read()
            && let Some(entry) = entries.get(&key)
        {
            return Ok(entry.clone());
        }

        let entry = build.await?;

        match self.entries.write() {
            Ok(mut entries) => Ok(entries.entry(key).or_insert(entry).clone()),
            Err(_) => Ok(entry),
        }
    }
}

impl<T: ?Sized> Default for Cache<T> {
    fn default() -> Self {
        Self::new()
    }
}
