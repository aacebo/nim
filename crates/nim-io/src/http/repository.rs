use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{
    ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED,
};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use nim_ai::resources::{Asset, AssetData, Repository, Resource, Uri};

use crate::Download;

use super::cache::{Cache, Entry};

pub struct HttpRepository {
    base: Uri,
}

impl HttpRepository {
    pub fn new(base: Uri) -> Self {
        Self { base }
    }
}

impl Repository for HttpRepository {
    fn exists<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        Box::pin(async move { self.resolve(path).await.is_ok() })
    }

    fn get<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Asset>> + Send + 'a>> {
        Box::pin(async move { Ok(Asset::file(self.resolve(path).await?.path()?)) })
    }

    fn read<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<AssetData>> + Send + 'a>> {
        Box::pin(async move {
            if path.as_os_str().is_empty() || path.as_os_str().to_string_lossy().ends_with('/') {
                return Err(nim_error::Diagnostic::message("HTTP repository listing is not supported"));
            }

            let path = self.resolve(path).await?;
            Ok(AssetData::File(tokio::fs::read(path.path()?).await?))
        })
    }

    fn resolve<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Resource>> + Send + 'a>> {
        Box::pin(async move {
            let filename = path
                .to_str()
                .ok_or_else(|| nim_error::Diagnostic::message(format!("{path:?} is not utf-8")))?;
            let uri = self.base.join(filename)?;
            let key = hex::encode(Sha256::digest(uri.to_string().as_bytes()));
            let cache = Cache::new(&key);
            let mut progress = Download::new(&self.base.to_string(), filename);
            let _lock = cache.lock().await?;
            let cached = cache.get().await?;
            let client = reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(120))
                .no_gzip()
                .no_brotli()
                .no_deflate()
                .no_zstd()
                .build()?;
            let mut request = client.get(uri.to_string()).header(ACCEPT_ENCODING, "identity");
            let mut conditional = false;

            if let Some((entry, _)) = &cached {
                if let Some(etag) = &entry.etag {
                    request = request.header(IF_NONE_MATCH, etag);
                    conditional = true;
                } else if let Some(last_modified) = &entry.last_modified {
                    request = request.header(IF_MODIFIED_SINCE, last_modified);
                    conditional = true;
                }
            }

            progress.start();

            let result: nim_error::Result<(PathBuf, u64, bool)> = async {
                let mut response = match request.send().await {
                    Ok(response) => response,
                    Err(error) => {
                        if (error.is_connect() || error.is_timeout())
                            && let Some((entry, path)) = &cached
                        {
                            return Ok((path.clone(), entry.size, true));
                        }

                        return Err(error.into());
                    }
                };

                if response.url().path().ends_with('/') {
                    return Err(nim_error::Diagnostic::message("HTTP repository listing is not supported"));
                }

                if response.status() == StatusCode::NOT_MODIFIED {
                    if !conditional {
                        return Err(nim_error::Diagnostic::message(
                            "HTTP server returned an unexpected 304 response",
                        ));
                    }

                    let (entry, path) = cached
                        .as_ref()
                        .ok_or_else(|| nim_error::Diagnostic::message("HTTP server returned 304 without a valid cache entry"))?;
                    return Ok((path.clone(), entry.size, true));
                }

                response = response.error_for_status()?;

                if !response.status().is_success()
                    || response.status() == StatusCode::PARTIAL_CONTENT
                    || response.headers().contains_key(CONTENT_RANGE)
                {
                    return Err(nim_error::Diagnostic::message(format!(
                        "HTTP response {} does not contain a complete resource",
                        response.status()
                    )));
                }

                if let Some(encoding) = response.headers().get(CONTENT_ENCODING)
                    && !encoding.as_bytes().eq_ignore_ascii_case(b"identity")
                {
                    return Err(nim_error::Diagnostic::message(
                        "HTTP response has an unsupported content encoding",
                    ));
                }

                let size = response
                    .headers()
                    .get(CONTENT_LENGTH)
                    .map(|value| {
                        value
                            .to_str()
                            .map_err(nim_error::Diagnostic::from)?
                            .parse::<u64>()
                            .map_err(nim_error::Diagnostic::from)
                    })
                    .transpose()?;
                let etag = response
                    .headers()
                    .get(ETAG)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                let last_modified = response
                    .headers()
                    .get(LAST_MODIFIED)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                progress.reset(size);
                let temporary = cache.temporary()?;
                let mut file = tokio::fs::File::from_std(temporary.reopen()?);
                let mut hash = Sha256::new();
                let mut downloaded = 0u64;

                loop {
                    let chunk = match response.chunk().await {
                        Ok(Some(chunk)) => chunk,
                        Ok(None) => break,
                        Err(error) => {
                            if error.is_timeout()
                                && let Some((entry, path)) = &cached
                            {
                                return Ok((path.clone(), entry.size, true));
                            }

                            return Err(error.into());
                        }
                    };
                    file.write_all(&chunk).await?;
                    hash.update(&chunk);
                    downloaded = downloaded
                        .checked_add(chunk.len() as u64)
                        .ok_or_else(|| nim_error::Diagnostic::message("HTTP resource size overflow"))?;
                    progress.update(chunk.len());
                }

                if size.is_some_and(|size| size != downloaded) {
                    return Err(nim_error::Diagnostic::message(
                        "HTTP response length does not match Content-Length",
                    ));
                }

                file.flush().await?;
                file.sync_all().await?;
                drop(file);
                let entry = Entry {
                    hash: hex::encode(hash.finalize()),
                    size: downloaded,
                    etag,
                    last_modified,
                };
                let path = cache.publish(temporary, &entry).await?;

                Ok((path, downloaded, false))
            }
            .await;

            match result {
                Ok((path, size, from_cache)) => {
                    if from_cache {
                        progress.cached();
                    } else {
                        progress.complete();
                    }

                    Ok(Resource::new(uri).resolved(path, size))
                }
                Err(error) => {
                    progress.failed();
                    Err(error)
                }
            }
        })
    }
}
