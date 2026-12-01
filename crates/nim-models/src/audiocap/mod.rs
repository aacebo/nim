use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod captioner;
mod config;
mod model;
mod processor;

pub use captioner::AudioCapCaptioner;
pub use config::AudioCapConfig;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config = crate::files::json(repo, "config.json").await?;
    let capable = AudioCapCaptioner::new(config, crate::files::vars(repo, &device).await?)?;
    let tokenizer_id = "wsntxxn/audiocaps-simple-tokenizer".parse()?;
    let tokenizer_repo = data_source.load(&tokenizer_id).await?;

    Ok(ModelBuilder::new(id.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(tokenizer_repo.as_ref()).await?)
        .captioner(Arc::new(capable))
        .build())
}
