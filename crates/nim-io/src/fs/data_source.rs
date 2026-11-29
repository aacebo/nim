use std::path::PathBuf;

use nim_ai::models::ModelId;
use nim_ai::resources::DataSource;

use crate::fs::FileSystemRepository;

pub struct FileSystem {
    root: PathBuf,
}

impl FileSystem {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl DataSource for FileSystem {
    type Repository = FileSystemRepository;

    fn load(&self, id: &ModelId) -> nim_error::Result<Self::Repository> {
        Ok(FileSystemRepository::new(self.root.join(id.to_string())))
    }
}
