use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub struct Cache {
    dir: PathBuf,
}

impl Cache {
    pub fn new(key: &str) -> Self {
        let dir = nim_ai::resources::cache::dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("urls")
            .join(key);

        Self { dir }
    }

    pub fn temporary(&self) -> nim_error::Result<tempfile::NamedTempFile> {
        Ok(tempfile::NamedTempFile::new_in(&self.dir)?)
    }

    pub async fn lock(&self) -> nim_error::Result<std::fs::File> {
        tokio::fs::create_dir_all(&self.dir).await?;
        let path = self.dir.join("lock");
        let file = tokio::task::spawn_blocking(move || -> std::io::Result<std::fs::File> {
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path)?;
            file.lock()?;
            Ok(file)
        })
        .await??;

        Ok(file)
    }

    pub async fn get(&self) -> nim_error::Result<Option<(Entry, PathBuf)>> {
        let bytes = match tokio::fs::read(self.dir.join("entry.json")).await {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let entry: Entry = match serde_json::from_slice(&bytes) {
            Ok(entry) => entry,
            Err(_) => return Ok(None),
        };

        if entry.hash.len() != 64
            || !entry
                .hash
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return Ok(None);
        }

        let path = self.dir.join(&entry.hash);

        if !entry.valid(&path).await? {
            return Ok(None);
        }

        Ok(Some((entry, path)))
    }

    pub async fn publish(&self, file: tempfile::NamedTempFile, entry: &Entry) -> nim_error::Result<PathBuf> {
        let path = self.dir.join(&entry.hash);

        if !entry.valid(&path).await? {
            file.persist(&path)?;
        }

        let metadata = self.temporary()?;
        let mut writer = tokio::fs::File::from_std(metadata.reopen()?);
        writer.write_all(&serde_json::to_vec(entry)?).await?;
        writer.flush().await?;
        writer.sync_all().await?;
        drop(writer);
        metadata.persist(self.dir.join("entry.json"))?;
        Ok(path)
    }
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    pub hash: String,
    pub size: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

impl Entry {
    async fn valid(&self, path: &Path) -> nim_error::Result<bool> {
        let mut file = match tokio::fs::File::open(path).await {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error.into()),
        };

        if file.metadata().await?.len() != self.size {
            return Ok(false);
        }

        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];

        loop {
            let count = file.read(&mut buffer).await?;

            if count == 0 {
                break;
            }

            hash.update(&buffer[..count]);
        }

        Ok(format!("{:x}", hash.finalize()) == self.hash)
    }
}
