use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod config;
mod detector;
mod model;
mod processor;

pub use config::DetrConfig;
pub use detector::DetrDetector;
pub use processor::DetrProcessor;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let meta = crate::files::json(repo, "config.json").await?;
    let config: DetrConfig = crate::files::json(repo, "config.json").await?;
    config.validate()?;
    let processor = crate::files::json(repo, "preprocessor_config.json").await?;
    let precision = nim_ai::precision()?;
    let compute = nim_ai::device()?;
    let mut device = nim_ai::select_device(compute.clone(), precision).await?;
    let mut weights = crate::weights::Weights::load(repo, device.clone(), precision).await?;

    if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
        device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
        weights = weights.device(device.clone());
    }

    let selected = device.clone();
    let capable = tokio::task::spawn_blocking(move || DetrDetector::new(&weights, selected, config, processor))
        .await
        .map_err(nim_error::Diagnostic::message)??;

    Ok(ModelBuilder::new(id.clone())
        .device(device.clone())
        .config(meta)
        .classifier(Arc::new(capable))
        .build())
}
