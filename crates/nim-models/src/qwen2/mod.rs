use std::sync::Arc;

use nim_ai::{Model, ModelBuilder, ModelId};

mod generator;

pub use generator::Qwen2Generator;

pub const MODEL: &str = "Qwen/Qwen2.5-1.5B-Instruct";
pub const QUANTIZED_MODEL: &str = "Qwen/Qwen2.5-1.5B-Instruct-GGUF";
pub const WEIGHTS: &str = "qwen2.5-1.5b-instruct-q4_k_m.gguf";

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
    let compute = nim_ai::device()?;
    let mut device = nim_ai::select_device(compute.clone(), precision).await?;
    let meta = crate::files::json(source, "config.json").await?;
    let config: crate::qwen::config::Config = crate::files::json(source, "config.json").await?;
    let capable = if quantized {
        let repo = data_source.load(id).await?;
        let path = crate::qwen::gguf::resolve(repo.as_ref(), id, &config, "qwen2", &device).await?;
        let selected = device.clone();
        tokio::task::spawn_blocking(move || Qwen2Generator::from_gguf(&config, &path, selected))
            .await
            .map_err(nim_error::Diagnostic::message)??
    } else {
        let mut weights = crate::weights::Weights::load(source, device.clone(), precision).await?;

        if precision.is_none() && weights.contains_dtype(burn::tensor::DType::BF16) {
            device = nim_ai::select_device(compute.clone(), Some(burn::tensor::DType::BF16)).await?;
            weights = weights.device(device.clone());
        }

        let selected = device.clone();
        tokio::task::spawn_blocking(move || Qwen2Generator::new(&config, &weights, selected))
            .await
            .map_err(nim_error::Diagnostic::message)??
    };

    let capable = Arc::new(capable);
    Ok(ModelBuilder::new(id.clone())
        .device(device.clone())
        .config(meta)
        .tokenizer(crate::files::tokenizer(source).await?)
        .completer(capable.clone())
        .stream_completer(capable.clone())
        .summarizer(capable)
        .build())
}
