use std::sync::Arc;

use nim_ai::models::{Model, ModelBuilder, ModelId};
use nim_ai::resources::Repository;

mod generator;

pub use generator::Qwen2Generator;

pub const MODEL: &str = "Qwen/Qwen2.5-1.5B-Instruct";
pub const QUANTIZED_MODEL: &str = "Qwen/Qwen2.5-1.5B-Instruct-GGUF";
pub const WEIGHTS: &str = "qwen2.5-1.5b-instruct-q4_k_m.gguf";

pub async fn load(id: &ModelId, repo: &dyn Repository) -> nim_error::Result<Model> {
    let device = crate::files::device()?;
    let companion;
    let quantized = matches!(id, ModelId::Id { name, .. } if name.ends_with("-GGUF"));
    let source: &dyn Repository = if let ModelId::Id { .. } = id
        && let Some(base) = id.to_string().strip_suffix("-GGUF")
    {
        companion = crate::files::repository(&base.parse()?).await?;
        companion.as_ref()
    } else {
        repo
    };

    let meta = crate::files::json(source, "config.json").await?;
    let config: candle_transformers::models::qwen2::Config = crate::files::json(source, "config.json").await?;
    let capable = if quantized {
        let weights = crate::files::gguf(repo, id).await?;
        Qwen2Generator::quantized(&config, crate::files::resolve(repo, &weights).await?, &device)?
    } else {
        Qwen2Generator::new(&config, crate::files::vars(repo, &device).await?)?
    };

    let capable = Arc::new(capable);
    Ok(ModelBuilder::new(id.clone())
        .device(device)
        .config(meta)
        .tokenizer(crate::files::tokenizer(source).await?)
        .completer(capable.clone())
        .summarizer(capable)
        .build())
}
