use std::sync::Arc;

use nim_ai::{Architecture, Model, ModelBuilder, ModelConfig, ModelId};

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

pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let (source_id, quantized) = crate::qwen::source_id(id)?;
    let precision = nim_ai::precision()?;

    if quantized && precision.is_some() {
        return Err(nim_error::Diagnostic::message(
            "NIM_MODEL_PRECISION cannot override a GGUF checkpoint",
        ));
    }

    let repo = data_source.load(&source_id).await?;
    let source = repo.as_ref();

    let meta: ModelConfig = crate::files::json(source, "config.json").await?;
    let causal = meta.architectures.iter().any(|a| matches!(a, Architecture::Qwen3ForCausalLM));
    let mut builder = ModelBuilder::new(id.clone())
        .config(meta.clone())
        .tokenizer(crate::files::tokenizer(source).await?);

    if causal {
        let config: crate::qwen::config::Config = crate::files::json(source, "config.json").await?;
        let compute = nim_ai::device()?;
        let mut device = nim_ai::select_device(compute.clone(), precision).await?;
        let capable = if quantized {
            let repo = data_source.load(id).await?;
            let path = crate::qwen::gguf::resolve(repo.as_ref(), id, &config, "qwen3", &device).await?;
            let selected = device.clone();
            tokio::task::spawn_blocking(move || Qwen3Generator::from_gguf(&config, &path, selected))
                .await
                .map_err(nim_error::Diagnostic::message)??
        } else {
            let mut weights = crate::weights::Weights::load(source, device.clone(), precision).await?;

            if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
                device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
                weights = weights.device(device.clone());
            }

            let quantized = match precision {
                None => weights.is_quantized(),
                Some(burn::tensor::DType::QFloat(_)) => true,
                Some(_) => false,
            };
            let selected = device.clone();
            tokio::task::spawn_blocking(move || Qwen3Generator::new(&config, &weights, selected, quantized))
                .await
                .map_err(nim_error::Diagnostic::message)??
        };

        builder = builder.device(device.clone());
        let capable = Arc::new(capable);
        builder = builder
            .completer(capable.clone())
            .stream_completer(capable.clone())
            .summarizer(capable);
    } else if meta.architectures.iter().any(|a| matches!(a, Architecture::Qwen3Model)) && !quantized {
        let config: crate::qwen::config::Config = crate::files::json(source, "config.json").await?;
        let compute = nim_ai::device()?;
        let mut device = nim_ai::select_device(compute.clone(), precision).await?;
        let mut weights = crate::weights::Weights::load(source, device.clone(), precision).await?;

        if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
            device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
            weights = weights.device(device.clone());
        }

        builder = builder.device(device.clone());
        let capable = tokio::task::spawn_blocking(move || Qwen3Embedder::new(&config, &weights, device))
            .await
            .map_err(nim_error::Diagnostic::message)??;

        builder = builder.embedder(Arc::new(capable));
    } else {
        return Err(nim_error::Diagnostic::message(format!(
            "{id} has an unsupported Qwen3 architecture"
        )));
    }

    Ok(builder.build())
}
