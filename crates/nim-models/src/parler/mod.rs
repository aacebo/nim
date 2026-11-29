use std::sync::Arc;

use nim_ai::models::{Model, ModelBuilder, ModelRef};
use nim_ai::resources::Repository;

mod config;
mod decoder;
mod model;
mod processor;
mod synthesizer;
mod voice;
mod weights;

pub use config::ParlerConfig;
pub use processor::ParlerProcessor;
pub use synthesizer::ParlerSynthesizer;
pub use voice::*;

pub const MODEL: &str = "parler-tts/parler-tts-mini-v1.1";

pub async fn load(model: &ModelRef, repo: &dyn Repository) -> nim_error::Result<Model> {
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config = ParlerConfig::new(repo).await?;
    let processor = ParlerProcessor::new(&config).await?;
    let capable = ParlerSynthesizer::new(config, processor, crate::files::vars(repo, &device).await?)?;
    Ok(ModelBuilder::new(model.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(repo).await?)
        .synthesizer(Arc::new(capable))
        .build())
}
