use std::sync::Arc;

use nim_ai::models::{Model, ModelBuilder, ModelRef};
use nim_ai::resources::Repository;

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

pub async fn load(model: &ModelRef, repo: &dyn Repository) -> nim_error::Result<Model> {
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config: DetrConfig = crate::files::json(repo, "config.json").await?;
    config.validate()?;
    let processor = crate::files::json(repo, "preprocessor_config.json").await?;
    let capable = DetrDetector::new(crate::files::vars(repo, &device).await?, config, processor)?;
    Ok(ModelBuilder::new(model.clone())
        .device(device)
        .config(meta)
        .classifier(Arc::new(capable))
        .build())
}
