use std::sync::Arc;

use nim_ai::{ClassifyMode, Model, ModelBuilder, ModelConfig, ModelId};

mod attention;
mod classifier;
mod config;
mod decoder;
mod embeddings;
mod encoder;
pub mod generate;
mod model;
mod summarizer;
mod zero_shot;

pub use classifier::BartClassifier;
pub use config::BartConfig;
pub use decoder::{BartDecoder, BartDecoderLayer};
pub use embeddings::BartLearnedPositionalEmbedding;
pub use encoder::{BartEncoder, BartEncoderLayer};
pub use model::Bart;
pub use summarizer::BartSummarizer;
pub use zero_shot::BartZeroShotClassifier;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let config: BartConfig = crate::files::json(repo, "config.json").await?;
    let vars = crate::files::vars(repo, &device).await?;
    let mut builder = ModelBuilder::new(id.clone())
        .device(device)
        .config(meta.clone())
        .tokenizer(crate::files::tokenizer(repo).await?);

    if !config.id2label.is_empty() && (meta.is_sequence_classification() || meta.is_token_classification()) {
        let mode = if meta.is_sequence_classification() {
            ClassifyMode::Whole
        } else {
            ClassifyMode::Regions
        };

        if meta.is_sequence_classification() && BartZeroShotClassifier::supports(&config) {
            builder = builder.classifier(Arc::new(BartZeroShotClassifier::new(&config, vars)?));
        } else {
            builder = builder.classifier(Arc::new(BartClassifier::new(&config, vars, mode)?));
        }
    } else {
        builder = builder.summarizer(Arc::new(BartSummarizer::new(&config, vars)?));
    }

    Ok(builder.build())
}
