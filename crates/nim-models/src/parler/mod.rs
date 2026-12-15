use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod config;
mod dac;
mod model;
mod processor;
mod synthesizer;
mod t5;
mod voice;

pub use config::*;
pub use processor::ParlerProcessor;
pub use synthesizer::ParlerSynthesizer;
pub use voice::*;

pub const MODEL: &str = "parler-tts/parler-tts-mini-v1.1";

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let meta = crate::files::json(repo, "config.json").await?;
    let config = ParlerConfig::new(repo).await?;
    let processor = ParlerProcessor::new(&config, data_source).await?;
    let precision = nim_ai::precision()?;
    let compute = nim_ai::device()?;
    let mut device = nim_ai::select_device(compute.clone(), precision).await?;
    let mut weights = crate::weights::Weights::load(repo, device.clone(), precision).await?;

    if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
        device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
        weights = weights.device(device.clone());
    }

    let selected = device.clone();
    let capable = tokio::task::spawn_blocking(move || ParlerSynthesizer::new(config, processor, &weights, selected))
        .await
        .map_err(nim_error::Diagnostic::message)??;

    Ok(ModelBuilder::new(id.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(repo).await?)
        .synthesizer(Arc::new(capable))
        .build())
}
