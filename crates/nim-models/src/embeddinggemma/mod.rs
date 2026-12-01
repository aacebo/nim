use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod embedder;
mod model;

pub use embedder::EmbeddingGemmaEmbedder;

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let repo = repo.as_ref();
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let capable = EmbeddingGemmaEmbedder::new(repo, &device).await?;
    Ok(ModelBuilder::new(id.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(repo).await?)
        .embedder(Arc::new(capable))
        .build())
}
