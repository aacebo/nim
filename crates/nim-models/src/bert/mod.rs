use std::sync::Arc;

use nim_ai::ClassifyMode;
use nim_ai::models::{Model, ModelBuilder, ModelConfig, ModelRef};
use nim_ai::resources::Repository;

mod classifier;
mod config;
mod embedder;
mod keybert;
mod model;

pub use classifier::BertClassifier;
pub use config::{BertActivation, BertConfig};
pub use embedder::BertEmbedder;
pub use keybert::KeyBert;
pub use model::Bert;

pub async fn load(model: &ModelRef, repo: &dyn Repository) -> nim_error::Result<Model> {
    let device = crate::files::device()?;
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let config: BertConfig = crate::files::json(repo, "config.json").await?;
    let vars = crate::files::vars(repo, &device).await?;
    let mut builder = ModelBuilder::new(model.clone())
        .device(device)
        .config(meta.clone())
        .tokenizer(crate::files::tokenizer(repo).await?);

    if !config.id2label.is_empty() && (meta.is_sequence_classification() || meta.is_token_classification()) {
        let mode = if meta.is_sequence_classification() {
            ClassifyMode::Whole
        } else {
            ClassifyMode::Regions
        };

        builder = builder.classifier(Arc::new(BertClassifier::new(vars, &config, mode)?));
    } else {
        let capable = Arc::new(KeyBert::new(BertEmbedder::new(vars, &config)?));
        builder = builder.embedder(capable.clone()).classifier(capable);
    }

    Ok(builder.build())
}
