use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod config;
mod embedder;
mod model;

pub use embedder::EmbeddingGemmaEmbedder;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let precision = nim_ai::precision()?;
    let compute = nim_ai::device()?;
    let mut device = nim_ai::select_device(compute.clone(), precision).await?;
    let mut weights = crate::weights::Weights::load(repo, device.clone(), precision).await?;

    if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
        device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
        weights = weights.device(device.clone());
    }

    let meta = crate::files::json(repo, "config.json").await?;
    let capable = EmbeddingGemmaEmbedder::new(repo, weights, device.clone(), precision).await?;
    Ok(ModelBuilder::new(id.clone())
        .device(device.clone())
        .config(meta)
        .tokenizer(crate::files::tokenizer(repo).await?)
        .embedder(Arc::new(capable))
        .build())
}
