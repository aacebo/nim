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
    let device = crate::files::device()?;
    let meta: ModelConfig = crate::files::json(repo, "config.json").await?;
    let config: BertConfig = crate::files::json(repo, "config.json").await?;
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

        builder = builder.classifier(Arc::new(BertClassifier::new(vars, &config, mode)?));
    } else {
        let mut embedder = BertEmbedder::new(vars, &config)?;

        if id.to_string() == TOOLRET_MODEL {
            embedder = embedder.pooling(nim_ai::Pooling::Cls).tool_retrieval();
        }

        let capable = Arc::new(KeyBert::new(embedder));
        builder = builder.embedder(capable.clone()).classifier(capable);
    }

    Ok(builder.build())
}
