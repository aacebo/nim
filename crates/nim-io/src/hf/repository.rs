use std::path::Path;
use std::sync::{Arc, Mutex};

use futures_util::{StreamExt, pin_mut};
use hf_hub::progress::{DownloadEvent, ProgressEvent, ProgressHandler};
use hf_hub::repository::RepoTreeEntry;
use hf_hub::{HFClient, HFError, HFRepository, RepoTypeModel};

use nim_ai::models::ModelId;
use nim_ai::resources::{Asset, AssetData, Repository, Resource, Uri, cache};

use crate::Download;

pub struct HuggingFaceRepository {
    repo: HFRepository<RepoTypeModel>,
    endpoint: String,
    id: String,
}

impl HuggingFaceRepository {
    pub fn new(id: &ModelId) -> nim_error::Result<Self> {
        let ModelId::Id { group, name } = id else {
            return Err(nim_error::Diagnostic::message(format!(
                "Hugging Face source cannot load {id}"
            )));
        };

        let mut builder = HFClient::builder();

        if let Some(dir) = cache::dir() {
            builder = builder.cache_dir(dir);
        }

        let client = builder.build()?;
        let endpoint = client.endpoint().to_string();
        let repo = client.model(group.as_deref().unwrap_or(""), name);

        Ok(Self {
            repo,
            endpoint,
            id: id.to_string(),
        })
    }
}

impl Repository for HuggingFaceRepository {
    fn exists<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = bool> + Send + 'a>> {
        Box::pin(async move { self.resolve(path).await.is_ok() })
    }

    fn get<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Asset>> + Send + 'a>> {
        Box::pin(async move { Ok(Asset::file(self.resolve(path).await?.path()?)) })
    }

    fn read<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<AssetData>> + Send + 'a>> {
        Box::pin(async move {
            let name = path
                .to_str()
                .ok_or_else(|| nim_error::Diagnostic::message(format!("{path:?} is not utf-8")))?;

            if !name.is_empty() {
                match self.repo.download_file().filename(name).local_files_only(true).send().await {
                    Ok(cached) if tokio::fs::metadata(&cached).await?.is_file() => {
                        return Ok(AssetData::File(tokio::fs::read(cached).await?));
                    }
                    Ok(_) | Err(HFError::LocalEntryNotFound { .. } | HFError::EntryNotFound { .. }) => {}
                    Err(error) => return Err(error.into()),
                }

                let entries = self.repo.get_paths_info().paths(vec![name.to_string()]).send().await?;

                match entries.into_iter().find(|entry| match entry {
                    RepoTreeEntry::File { path: entry, .. } | RepoTreeEntry::Directory { path: entry, .. } => {
                        Path::new(entry) == path
                    }
                }) {
                    Some(RepoTreeEntry::File { .. }) => {
                        let resource = self.resolve(path).await?;
                        return Ok(AssetData::File(tokio::fs::read(resource.path()?).await?));
                    }
                    Some(RepoTreeEntry::Directory { .. }) => {}
                    None => {
                        return Err(nim_error::Diagnostic::from(std::io::Error::new(
                            std::io::ErrorKind::NotFound,
                            format!("{path:?} not found in {}", self.id),
                        )));
                    }
                }
            }

            let stream = self.repo.list_tree().path_in_repo(name).send()?;
            pin_mut!(stream);
            let mut assets = Vec::new();

            while let Some(entry) = stream.next().await {
                assets.push(match entry? {
                    RepoTreeEntry::File { path, .. } => Asset::file(path),
                    RepoTreeEntry::Directory { path, .. } => Asset::directory(path),
                });
            }

            assets.sort_by(|left, right| left.path().cmp(right.path()));
            assets.dedup_by(|left, right| left.path() == right.path());

            Ok(AssetData::Directory(assets))
        })
    }

    fn resolve<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Resource>> + Send + 'a>> {
        Box::pin(async move {
            let name = path
                .to_str()
                .ok_or_else(|| nim_error::Diagnostic::message(format!("{path:?} is not utf-8")))?;

            if name.is_empty() {
                let cached = self.repo.download_file().filename("").local_files_only(true).send().await?;
                return Resource::from_path(cached).await;
            }

            let mut url = url::Url::parse(&self.endpoint)?;

            {
                let mut segments = url
                    .path_segments_mut()
                    .map_err(|_| nim_error::Diagnostic::message("invalid Hugging Face endpoint"))?;
                segments.pop_if_empty();
                segments.extend(self.id.split('/'));
                segments.extend(["resolve", "main"]);
                segments.extend(name.split('/'));
            }

            let uri = Uri::parse(url.as_str())?;
            let progress = Download::new(&self.id, name);

            match self.repo.download_file().filename(name).local_files_only(true).send().await {
                Ok(cached) => {
                    progress.cached();
                    return Ok(Resource::new(uri).resolved(cached.clone(), tokio::fs::metadata(cached).await?.len()));
                }
                Err(HFError::LocalEntryNotFound { .. } | HFError::EntryNotFound { .. }) => {}
                Err(error) => return Err(error.into()),
            }

            progress.start();

            let progress = Arc::new(DownloadProgress {
                state: Mutex::new((progress, 0)),
            });

            match self
                .repo
                .download_file()
                .filename(name)
                .progress(progress.clone())
                .send()
                .await
            {
                Ok(cached) => {
                    if let Ok(state) = progress.state.lock() {
                        state.0.complete();
                    }

                    Ok(Resource::new(uri).resolved(cached.clone(), tokio::fs::metadata(cached).await?.len()))
                }
                Err(error) => {
                    if let Ok(state) = progress.state.lock() {
                        state.0.failed();
                    }

                    Err(error.into())
                }
            }
        })
    }
}

struct DownloadProgress {
    state: Mutex<(Download, u64)>,
}

impl ProgressHandler for DownloadProgress {
    fn on_progress(&self, event: &ProgressEvent) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };

        let completed = match event {
            ProgressEvent::Download(DownloadEvent::Start { total_bytes, .. }) => {
                state.0.reset(Some(*total_bytes));
                state.1 = 0;
                return;
            }
            ProgressEvent::Download(DownloadEvent::Progress { files }) => {
                files.iter().map(|file| file.bytes_completed).max().unwrap_or(0)
            }
            ProgressEvent::Download(DownloadEvent::AggregateProgress { bytes_completed, .. }) => *bytes_completed,
            _ => return,
        };

        let delta = completed.saturating_sub(state.1);
        state.1 = state.1.max(completed);
        state.0.update(usize::try_from(delta).unwrap_or(usize::MAX));
    }
}
