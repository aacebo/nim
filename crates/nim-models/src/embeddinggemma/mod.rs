use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId, Repository};

mod embedder;
mod model;

pub use embedder::EmbeddingGemmaEmbedder;

pub async fn load(id: &ModelId, repo: &dyn Repository) -> nim_error::Result<Model> {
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
