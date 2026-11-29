use std::sync::Arc;

use nim_ai::models::{Model, ModelBuilder, ModelRef};
use nim_ai::resources::Repository;

mod embedder;
mod model;

pub use embedder::EmbeddingGemmaEmbedder;

pub async fn load(model: &ModelRef, repo: &dyn Repository) -> nim_error::Result<Model> {
    let device = crate::files::device()?;
    let meta = crate::files::json(repo, "config.json").await?;
    let capable = EmbeddingGemmaEmbedder::new(repo, &device).await?;
    Ok(ModelBuilder::new(model.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(repo).await?)
        .embedder(Arc::new(capable))
        .build())
}
