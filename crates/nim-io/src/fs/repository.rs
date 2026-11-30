use std::path::{Path, PathBuf};

use nim_ai::resources::{Asset, AssetData, Repository, Resource};

pub struct FileSystemRepository {
    root: PathBuf,
}

impl FileSystemRepository {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }
}

impl Repository for FileSystemRepository {
    fn exists<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        Box::pin(async move { tokio::fs::try_exists(self.root.join(path)).await.unwrap_or(false) })
    }

    fn get<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Asset>> + Send + 'a>> {
        Box::pin(async move {
            let resource = self.resolve(path).await?;
            let path = resource.path()?;

            match tokio::fs::metadata(path).await?.is_dir() {
                true => Ok(Asset::directory(path)),
                false => Ok(Asset::file(path)),
            }
        })
    }

    fn read<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<AssetData>> + Send + 'a>> {
        Box::pin(async move {
            let local = self.root.join(path);

            if !tokio::fs::metadata(&local).await?.is_dir() {
                return Ok(AssetData::File(tokio::fs::read(local).await?));
            }

            let mut assets = Vec::new();
            let mut entries = tokio::fs::read_dir(local).await?;

            while let Some(entry) = entries.next_entry().await? {
                let path = path.join(entry.file_name());

                assets.push(match entry.file_type().await?.is_dir() {
                    true => Asset::directory(path),
                    false => Asset::file(path),
                });
            }

            Ok(AssetData::Directory(assets))
        })
    }

    fn resolve<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Resource>> + Send + 'a>> {
        Box::pin(async move {
            let path = self.root.join(path);

            match tokio::fs::try_exists(&path).await? {
                true => Resource::from_path(path).await,
                false => Err(nim_error::Diagnostic::from(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("{} not found", path.display()),
                ))),
            }
        })
    }
}
