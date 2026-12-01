use std::sync::Arc;

use nim_ai::{ClassifyMode, Model, ModelBuilder, ModelConfig, ModelId};

mod classifier;
mod config;
mod model;
mod splitter;

pub use classifier::DistilBertClassifier;
pub use config::{DistilBertActivation, DistilBertConfig};
pub use model::DistilBert;
pub use splitter::DistilBertSplitter;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let config: DistilBertConfig = crate::files::json(repo, "config.json").await?;
    let vars = crate::files::vars(repo, &device).await?;
    let mut builder = ModelBuilder::new(id.clone())
        .device(device)
        .config(meta.clone())
        .tokenizer(crate::files::tokenizer(repo).await?);

    if meta.is_token_classification()
        && config.id2label.get("0").is_some_and(|v| v == "O")
        && config.id2label.get("1").is_some_and(|v| v == "separator")
        && config.id2label.len() == 2
    {
        builder = builder.splitter(Arc::new(DistilBertSplitter::new(vars, &config)?));
    } else if !config.id2label.is_empty() && (meta.is_sequence_classification() || meta.is_token_classification()) {
        let mode = if meta.is_sequence_classification() {
            ClassifyMode::Whole
        } else {
            ClassifyMode::Regions
        };

        builder = builder.classifier(Arc::new(DistilBertClassifier::new(vars, &config, mode)?));
    } else {
        return Err(nim_error::Diagnostic::message(format!(
            "{id} has no compatible classification head"
        )));
    }

    Ok(builder.build())
}
