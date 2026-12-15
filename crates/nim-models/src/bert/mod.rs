use std::sync::Arc;

use nim_ai::{ClassifyMode, Model, ModelBuilder, ModelConfig, ModelId};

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

pub const TOOLRET_MODEL: &str = "mangopy/ToolRet-trained-bge-base-en-v1.5";

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let mut config: BertConfig = crate::files::json(repo, "config.json").await?;
    let precision = nim_ai::precision()?;
    let compute = nim_ai::device()?;
    let mut device = nim_ai::select_device(compute.clone(), precision).await?;
    let mut weights = crate::weights::Weights::load(repo, device.clone(), precision).await?;

    if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
        device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
        weights = weights.device(device.clone());
    }

    let mut tokenizer = crate::files::tokenizer(repo).await?;

    if config.model_type == nim_ai::ModelType::Roberta {
        let maximum = config
            .max_position_embeddings
            .checked_sub(config.pad_token_id.saturating_add(1))
            .filter(|value| *value > 0)
            .ok_or_else(|| nim_error::Diagnostic::message("invalid RoBERTa position configuration"))?;
        let mut truncation = tokenizer.get_truncation().cloned().unwrap_or(tokenizers::TruncationParams {
            max_length: maximum,
            ..Default::default()
        });
        truncation.max_length = truncation.max_length.min(maximum);
        tokenizer
            .with_truncation(Some(truncation))
            .map_err(nim_error::Diagnostic::message)?;
    }

    let mut builder = ModelBuilder::new(id.clone())
        .device(device.clone())
        .config(meta.clone())
        .tokenizer(tokenizer);

    if meta.is_sequence_classification() || meta.is_token_classification() {
        let mode = if meta.is_sequence_classification() {
            ClassifyMode::Whole
        } else {
            ClassifyMode::Regions
        };

        if config.id2label.is_empty() {
            let name = if config.model_type == nim_ai::ModelType::Roberta && mode == ClassifyMode::Whole {
                "classifier.out_proj.weight"
            } else {
                "classifier.weight"
            };
            let labels = weights
                .shape(name)
                .and_then(|shape| shape.first())
                .copied()
                .filter(|value| *value > 0)
                .ok_or_else(|| nim_error::Diagnostic::message("classification checkpoint has no labels"))?;
            config.id2label = (0..labels)
                .map(|index| (index.to_string(), format!("LABEL_{index}")))
                .collect();
        }

        let classifier = tokio::task::spawn_blocking(move || BertClassifier::new(&weights, device, &config, mode))
            .await
            .map_err(nim_error::Diagnostic::message)??;

        builder = builder.classifier(Arc::new(classifier));
    } else {
        let mut embedder = tokio::task::spawn_blocking(move || BertEmbedder::new(&weights, device, &config))
            .await
            .map_err(nim_error::Diagnostic::message)??;

        if id.to_string() == TOOLRET_MODEL {
            embedder = embedder.pooling(nim_ai::Pooling::Cls).tool_retrieval();
        }

        let capable = Arc::new(KeyBert::new(embedder));
        builder = builder.embedder(capable.clone()).classifier(capable);
    }

    Ok(builder.build())
}
