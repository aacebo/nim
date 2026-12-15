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
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let config: DistilBertConfig = crate::files::json(repo, "config.json").await?;
    let precision = nim_ai::precision()?;
    let compute = nim_ai::device()?;
    let mut device = nim_ai::select_device(compute.clone(), precision).await?;
    let mut weights = crate::weights::Weights::load(repo, device.clone(), precision).await?;

    if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
        device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
        weights = weights.device(device.clone());
    }

    let mut builder = ModelBuilder::new(id.clone())
        .device(device.clone())
        .config(meta.clone())
        .tokenizer(crate::files::tokenizer(repo).await?);

    if meta.is_token_classification()
        && config.id2label.get("0").is_some_and(|v| v == "O")
        && config.id2label.get("1").is_some_and(|v| v == "separator")
        && config.id2label.len() == 2
    {
        let capable = tokio::task::spawn_blocking(move || DistilBertSplitter::new(&weights, device, &config))
            .await
            .map_err(nim_error::Diagnostic::message)??;

        builder = builder.splitter(Arc::new(capable));
    } else if !config.id2label.is_empty() && (meta.is_sequence_classification() || meta.is_token_classification()) {
        let mode = if meta.is_sequence_classification() {
            ClassifyMode::Whole
        } else {
            ClassifyMode::Regions
        };

        let capable = tokio::task::spawn_blocking(move || DistilBertClassifier::new(&weights, device, &config, mode))
            .await
            .map_err(nim_error::Diagnostic::message)??;

        builder = builder.classifier(Arc::new(capable));
    } else {
        return Err(nim_error::Diagnostic::message(format!(
            "{id} has no compatible classification head"
        )));
    }

    Ok(builder.build())
}
