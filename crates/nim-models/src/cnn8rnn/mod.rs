use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod classifier;
mod config;
mod model;
mod processor;

pub use classifier::Cnn8RnnClassifier;
pub use config::Cnn8RnnConfig;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let config = crate::files::json(repo, "config.json").await?;
    let data = repo.read(std::path::Path::new("classes.txt")).await?;
    let labels = std::str::from_utf8(
        data.bytes()
            .ok_or_else(|| nim_error::Diagnostic::message("classes.txt is not a file"))?,
    )?
    .lines()
    .map(str::to_string)
    .collect();
    let capable = Cnn8RnnClassifier::new(config, labels, crate::files::vars(repo, &device).await?)?;
    Ok(ModelBuilder::new(id.clone())
        .device(device)
        .config(meta)
        .classifier(Arc::new(capable))
        .build())
}
