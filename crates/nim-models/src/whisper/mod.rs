use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelConfig, ModelId};

mod captioner;
mod config;
mod model;
mod processor;
mod transcriber;

pub use captioner::WhisperCaptioner;
pub use config::WhisperConfig;
pub use processor::WhisperProcessor;
pub use transcriber::WhisperTranscriber;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let config: WhisperConfig = crate::files::json(repo, "config.json").await?;
    let processor = crate::files::json(repo, "preprocessor_config.json").await?;
    let vars = crate::files::vars(repo, &device).await?;
    let mut builder = ModelBuilder::new(id.clone())
        .device(device)
        .config(meta.clone())
        .tokenizer(crate::files::tokenizer(repo).await?);

    if meta.is_audio_captioning() {
        builder = builder.captioner(Arc::new(WhisperCaptioner::new(config, processor, vars)?));
    } else {
        builder = builder.transcriber(Arc::new(WhisperTranscriber::new(config, processor, vars)?));
    }

    Ok(builder.build())
}
