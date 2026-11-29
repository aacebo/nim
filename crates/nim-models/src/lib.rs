mod cache;

#[cfg(feature = "audio")]
pub mod audiocap;
pub mod bart;
pub mod bert;
#[cfg(feature = "audio")]
pub mod cnn8rnn;
#[cfg(feature = "vision")]
pub mod detr;
pub mod distilbert;
pub mod embeddinggemma;
#[cfg(feature = "vision")]
pub mod git;
#[cfg(feature = "vision")]
pub mod mobilenet;
#[cfg(feature = "audio")]
pub mod parler;
pub mod qwen;
pub mod qwen2;
pub mod qwen3;
#[cfg(feature = "audio")]
pub mod whisper;

use cache::*;

pub const DEFAULT_MAX_TOKENS: usize = 1024;
static MODELS: std::sync::LazyLock<Cache<nim_ai::models::Model>> = std::sync::LazyLock::new(Cache::new);

/// One cache of loaded models, keyed by `(model, api_key)` -- not one per capability. A model used
/// for two routines now loads its weights once.
#[tracing::instrument]
pub async fn load(model: &nim_ai::models::ModelRef) -> nim_error::Result<std::sync::Arc<nim_ai::models::Model>> {
    MODELS
        .get_or_build(Key::new(model), async {
            let device = device()?;

            Ok(std::sync::Arc::new(
                nim_ai::models::Model::new(model, device, candle_core::DType::F32).await?,
            ))
        })
        .await
}
