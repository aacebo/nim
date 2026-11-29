use std::sync::Arc;

use nim_ai::models::{Model, ModelBuilder, ModelRef};
use nim_ai::resources::Repository;

mod attention;
mod captioner;
mod config;
mod decoder;
mod model;
mod processor;
mod vision;

pub use captioner::GitCaptioner;
pub use config::{GitConfig, GitVisionConfig};
pub use processor::GitProcessor;

pub async fn load(model: &ModelRef, repo: &dyn Repository) -> nim_error::Result<Model> {
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config = crate::files::json(repo, "config.json").await?;
    let processor = crate::files::json(repo, "preprocessor_config.json").await?;
    let capable = GitCaptioner::new(config, processor, crate::files::vars(repo, &device).await?)?;
    Ok(ModelBuilder::new(model.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(repo).await?)
        .captioner(Arc::new(capable))
        .build())
}
