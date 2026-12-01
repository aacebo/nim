use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod backbone;
mod config;
mod detector;
mod model;
mod processor;
mod transformer;

pub use config::DetrConfig;
pub use detector::DetrDetector;
pub use model::DetrModel;
pub use processor::DetrProcessor;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config: DetrConfig = crate::files::json(repo, "config.json").await?;
    config.validate()?;
    let processor = crate::files::json(repo, "preprocessor_config.json").await?;
    let capable = DetrDetector::new(crate::files::vars(repo, &device).await?, config, processor)?;
    Ok(ModelBuilder::new(id.clone())
        .device(device)
        .config(meta)
        .classifier(Arc::new(capable))
        .build())
}
