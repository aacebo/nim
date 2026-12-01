use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod classifier;
mod config;
mod model;
mod processor;

pub use classifier::MobileNetClassifier;
pub use config::MobileNetConfig;
pub use model::MobileNetV2;
pub use processor::MobileNetProcessor;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config = crate::files::json(repo, "config.json").await?;
    let processor = crate::files::json(repo, "preprocessor_config.json").await?;
    let capable = MobileNetClassifier::new(crate::files::vars(repo, &device).await?, config, processor)?;
    Ok(ModelBuilder::new(id.clone())
        .device(device)
        .config(meta)
        .classifier(Arc::new(capable))
        .build())
}
