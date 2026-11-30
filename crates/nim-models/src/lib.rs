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

use nim_ai::models::{Architecture, Model, ModelConfig, ModelId, ModelType};

use cache::Cache;

pub const DEFAULT_MAX_TOKENS: usize = 1024;
static MODELS: LazyLock<Cache<Model>> = LazyLock::new(Cache::new);

#[tracing::instrument]
pub async fn load(id: &ModelId) -> nim_error::Result<Arc<Model>> {
    MODELS
        .get_or_build(id, async {
            let repo = files::repository(id).await?;
            let companion;
            let source = if let ModelId::Id { .. } = id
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
                return Ok(Arc::new(cnn8rnn::load(id, repo.as_ref()).await?));
            }

            #[cfg(feature = "audio")]
            if config.is_cnn14_audio_captioning() {
                return Ok(Arc::new(audiocap::load(id, repo.as_ref()).await?));
            }

            let loaded = match config.model_type {
                ModelType::Bert => bert::load(id, repo.as_ref()).await?,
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
                    bert::load(id, repo.as_ref()).await?
                }
                ModelType::Bart => bart::load(id, repo.as_ref()).await?,
                ModelType::DistilBert => distilbert::load(id, repo.as_ref()).await?,
                ModelType::Qwen2 => qwen2::load(id, repo.as_ref()).await?,
                ModelType::Qwen3 => qwen3::load(id, repo.as_ref()).await?,
                ModelType::Gemma3Text => embeddinggemma::load(id, repo.as_ref()).await?,
                #[cfg(feature = "audio")]
                ModelType::Whisper => whisper::load(id, repo.as_ref()).await?,
                #[cfg(feature = "audio")]
                ModelType::ParlerTTS => parler::load(id, repo.as_ref()).await?,
                #[cfg(feature = "vision")]
                ModelType::MobileNetV2 => mobilenet::load(id, repo.as_ref()).await?,
                #[cfg(feature = "vision")]
                ModelType::Detr => detr::load(id, repo.as_ref()).await?,
                #[cfg(feature = "vision")]
                ModelType::Git => git::load(id, repo.as_ref()).await?,
                other => {
                    return Err(nim_error::Diagnostic::message(format!(
                        "{id} has unsupported architecture `{other}`"
                    )));
                }
            };

            Ok(Arc::new(loaded))
        })
        .await
}
