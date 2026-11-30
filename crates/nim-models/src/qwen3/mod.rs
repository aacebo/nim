use std::sync::Arc;

use nim_ai::models::{Architecture, Model, ModelBuilder, ModelConfig, ModelRef};
use nim_ai::resources::Repository;

mod embedder;
mod generator;
mod repetition;
mod tool_constraint;

pub use embedder::Qwen3Embedder;
pub use generator::Qwen3Generator;

pub const MODEL: &str = "Qwen/Qwen3-32B";
pub const QUANTIZED_MODEL: &str = "Qwen/Qwen3-32B-GGUF";
pub const WEIGHTS: &str = "Qwen3-32B-Q4_K_M.gguf";
pub const COMPLETION_MODEL: &str = "Qwen/Qwen3-8B";
pub const COMPLETION_QUANTIZED_MODEL: &str = "Qwen/Qwen3-8B-GGUF";
pub const COMPLETION_WEIGHTS: &str = "Qwen3-8B-Q4_K_M.gguf";

pub async fn load(model: &ModelRef, repo: &dyn Repository) -> nim_error::Result<Model> {
    let device = crate::files::device()?;
    let companion;
    let quantized = matches!(model, ModelRef::Hub(id) if id.to_string().ends_with("-GGUF"));
    let source: &dyn Repository = if let ModelRef::Hub(id) = model
        && let Some(base) = id.to_string().strip_suffix("-GGUF")
    {
        companion = crate::files::repository(&base.parse()?).await?;
        companion.as_ref()
    } else {
        repo
    };

    let meta: ModelConfig = crate::files::json(source, "config.json").await?;
    let mut builder = ModelBuilder::new(model.clone())
        .device(device.clone())
        .config(meta.clone())
        .tokenizer(crate::files::tokenizer(source).await?);

    if meta.architectures.iter().any(|a| matches!(a, Architecture::Qwen3ForCausalLM)) {
        let config: candle_transformers::models::qwen3::Config = crate::files::json(source, "config.json").await?;
        let capable = if quantized {
            let weights = crate::files::gguf(repo, model).await?;
            Qwen3Generator::quantized(&config, crate::files::resolve(repo, &weights).await?, &device)?
        } else {
            Qwen3Generator::new(&config, crate::files::vars(repo, &device).await?)?
        };

        let capable = Arc::new(capable);
        builder = builder.completer(capable.clone()).summarizer(capable);
    } else if meta.architectures.iter().any(|a| matches!(a, Architecture::Qwen3Model)) && !quantized {
        builder = builder.embedder(Arc::new(Qwen3Embedder::new(repo, &device).await?));
    } else {
        return Err(nim_error::Diagnostic::message(format!(
            "{model} has an unsupported Qwen3 architecture"
        )));
    }

    Ok(builder.build())
}
