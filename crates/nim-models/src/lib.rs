mod cache;
mod files;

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

use std::sync::{Arc, LazyLock};

use nim_ai::models::{Architecture, Model, ModelConfig, ModelRef, ModelType};

use cache::Cache;

pub const DEFAULT_MAX_TOKENS: usize = 1024;
static MODELS: LazyLock<Cache<Model>> = LazyLock::new(Cache::new);

#[tracing::instrument]
pub async fn load(model: &ModelRef) -> nim_error::Result<Arc<Model>> {
    MODELS
        .get_or_build(model, async {
            let repo = files::repository(model).await?;
            let companion;
            let source = if let ModelRef::Hub(id) = model
                && let Some(base) = id.to_string().strip_suffix("-GGUF")
            {
                companion = files::repository(&base.parse()?).await?;
                companion.as_ref()
            } else {
                repo.as_ref()
            };

            let config: ModelConfig = files::json(source, "config.json").await?;

            #[cfg(feature = "audio")]
            if config.is_cnn8rnn_audio_classification() {
                return Ok(Arc::new(cnn8rnn::load(model, repo.as_ref()).await?));
            }

            #[cfg(feature = "audio")]
            if config.is_cnn14_audio_captioning() {
                return Ok(Arc::new(audiocap::load(model, repo.as_ref()).await?));
            }

            let loaded = match config.model_type {
                ModelType::Bert => bert::load(model, repo.as_ref()).await?,
                ModelType::Unknown
                    if config.architectures.iter().all(|a| {
                        matches!(
                            a,
                            Architecture::BertModel
                                | Architecture::BertForTokenClassification
                                | Architecture::BertForSequenceClassification
                                | Architecture::Other(_)
                        )
                    }) =>
                {
                    bert::load(model, repo.as_ref()).await?
                }
                ModelType::Bart => bart::load(model, repo.as_ref()).await?,
                ModelType::DistilBert => distilbert::load(model, repo.as_ref()).await?,
                ModelType::Qwen2 => qwen2::load(model, repo.as_ref()).await?,
                ModelType::Qwen3 => qwen3::load(model, repo.as_ref()).await?,
                ModelType::Gemma3Text => embeddinggemma::load(model, repo.as_ref()).await?,
                #[cfg(feature = "audio")]
                ModelType::Whisper => whisper::load(model, repo.as_ref()).await?,
                #[cfg(feature = "audio")]
                ModelType::ParlerTTS => parler::load(model, repo.as_ref()).await?,
                #[cfg(feature = "vision")]
                ModelType::MobileNetV2 => mobilenet::load(model, repo.as_ref()).await?,
                #[cfg(feature = "vision")]
                ModelType::Detr => detr::load(model, repo.as_ref()).await?,
                #[cfg(feature = "vision")]
                ModelType::Git => git::load(model, repo.as_ref()).await?,
                other => {
                    return Err(nim_error::Diagnostic::message(format!(
                        "{model} has unsupported architecture `{other}`"
                    )));
                }
            };

            Ok(Arc::new(loaded))
        })
        .await
}
