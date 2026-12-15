use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelConfig, ModelId};

mod captioner;
mod config;
mod model;
mod processor;
mod transcriber;

pub use captioner::WhisperCaptioner;
pub use config::{WhisperConfig, WhisperModelConfig};
pub use processor::WhisperProcessor;
pub use transcriber::WhisperTranscriber;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let config: WhisperConfig = crate::files::json(repo, "config.json").await?;
    let processor = crate::files::json(repo, "preprocessor_config.json").await?;
    let precision = nim_ai::precision()?;
    let compute = nim_ai::device()?;
    let mut device = nim_ai::select_device(compute.clone(), precision).await?;
    let mut weights = crate::weights::Weights::load(repo, device.clone(), precision).await?;

    if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
        device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
        weights = weights.device(device.clone());
    }

    let mut builder = ModelBuilder::new(id.clone())
        .device(device.clone())
        .config(meta.clone())
        .tokenizer(crate::files::tokenizer(repo).await?);

    if meta.is_audio_captioning() {
        let capable = tokio::task::spawn_blocking(move || WhisperCaptioner::new(config, processor, &weights, device))
            .await
            .map_err(nim_error::Diagnostic::message)??;

        builder = builder.captioner(Arc::new(capable));
    } else {
        let capable = tokio::task::spawn_blocking(move || WhisperTranscriber::new(config, processor, &weights, device))
            .await
            .map_err(nim_error::Diagnostic::message)??;

        builder = builder.transcriber(Arc::new(capable));
    }

    Ok(builder.build())
}
