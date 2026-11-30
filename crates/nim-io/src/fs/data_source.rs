use std::path::PathBuf;
use std::sync::Arc;

use nim_ai::models::ModelId;
use nim_ai::resources::{DataSource, Repository};

use crate::fs::FileSystemRepository;

pub struct FileSystem {
    root: PathBuf,
}

impl Default for FileSystem {
    fn default() -> Self {
        Self {
            root: nim_ai::resources::cache::dir().unwrap(),
        }
    }
}

impl FileSystem {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl DataSource for FileSystem {
    fn load<'a>(&'a self, id: &'a ModelId) -> futures_util::future::BoxFuture<'a, nim_error::Result<Arc<dyn Repository>>> {
        Box::pin(async move { Ok(Arc::new(FileSystemRepository::new(self.root.join(id.to_string()))) as Arc<dyn Repository>) })
    }
}
