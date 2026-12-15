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
    let meta = crate::files::json(repo, "config.json").await?;
    let config = crate::files::json(repo, "config.json").await?;
    let precision = nim_ai::precision()?;
    let compute = nim_ai::device()?;
    let mut device = nim_ai::select_device(compute.clone(), precision).await?;
    let mut weights = crate::weights::Weights::load(repo, device.clone(), precision).await?;

    if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
        device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
        weights = weights.device(device.clone());
    }

    let selected = device.clone();
    let capable = tokio::task::spawn_blocking(move || AudioCapCaptioner::new(config, &weights, selected))
        .await
        .map_err(nim_error::Diagnostic::message)??;

    let tokenizer_id = "wsntxxn/audiocaps-simple-tokenizer".parse()?;
    let tokenizer_repo = data_source.load(&tokenizer_id).await?;

    Ok(ModelBuilder::new(id.clone())
        .device(device.clone())
        .config(meta)
        .tokenizer(crate::files::tokenizer(tokenizer_repo.as_ref()).await?)
        .captioner(Arc::new(capable))
        .build())
}
