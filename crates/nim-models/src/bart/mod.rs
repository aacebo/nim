use std::sync::Arc;

use nim_ai::{ClassifyMode, Model, ModelBuilder, ModelConfig, ModelId};

mod classifier;
mod config;
pub mod generate;
mod model;
mod summarizer;
mod zero_shot;

pub use classifier::BartClassifier;
pub use config::{Activation, BartConfig};
pub use model::Bart;
pub use summarizer::BartSummarizer;
pub use zero_shot::BartZeroShotClassifier;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let config: BartConfig = crate::files::json(repo, "config.json").await?;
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

    if !config.id2label.is_empty() && (meta.is_sequence_classification() || meta.is_token_classification()) {
        let mode = if meta.is_sequence_classification() {
            ClassifyMode::Whole
        } else {
            ClassifyMode::Regions
        };

        if meta.is_sequence_classification() && BartZeroShotClassifier::supports(&config) {
            let capable = tokio::task::spawn_blocking(move || BartZeroShotClassifier::new(&config, &weights, device))
                .await
                .map_err(nim_error::Diagnostic::message)??;

            builder = builder.classifier(Arc::new(capable));
        } else {
            let capable = tokio::task::spawn_blocking(move || BartClassifier::new(&weights, device, &config, mode))
                .await
                .map_err(nim_error::Diagnostic::message)??;

            builder = builder.classifier(Arc::new(capable));
        }
    } else {
        let capable = tokio::task::spawn_blocking(move || BartSummarizer::new(&config, &weights, device))
            .await
            .map_err(nim_error::Diagnostic::message)??;

        builder = builder.summarizer(Arc::new(capable));
    }

    Ok(builder.build())
}
