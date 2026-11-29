use std::sync::Arc;

use nim_ai::models::{Model, ModelBuilder, ModelRef};
use nim_ai::resources::Repository;

mod captioner;
mod config;
mod model;
mod processor;

pub use captioner::AudioCapCaptioner;
pub use config::AudioCapConfig;

pub async fn load(model: &ModelRef, repo: &dyn Repository) -> nim_error::Result<Model> {
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config = crate::files::json(repo, "config.json").await?;
    let capable = AudioCapCaptioner::new(config, crate::files::vars(repo, &device).await?)?;
    let id = "wsntxxn/audiocaps-simple-tokenizer".parse()?;
    let tokenizer_repo = crate::files::repository(&ModelRef::Hub(id)).await?;

    Ok(ModelBuilder::new(model.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(tokenizer_repo.as_ref()).await?)
        .captioner(Arc::new(capable))
        .build())
}
