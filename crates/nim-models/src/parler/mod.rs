use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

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

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config = ParlerConfig::new(repo).await?;
    let processor = ParlerProcessor::new(&config, data_source).await?;
    let capable = ParlerSynthesizer::new(config, processor, crate::files::vars(repo, &device).await?)?;
    Ok(ModelBuilder::new(id.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(repo).await?)
        .synthesizer(Arc::new(capable))
        .build())
}
