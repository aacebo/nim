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

use nim_ai::{Architecture, Model, ModelConfig, ModelId, ModelType};

pub const DEFAULT_MAX_TOKENS: usize = 1024;

#[tracing::instrument(skip(data_source))]
pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let repo = data_source.load(id).await?;
    let companion;
    let source = if let ModelId::Id { .. } = id
        && let Some(base) = id.to_string().strip_suffix("-GGUF")
    {
        companion = data_source.load(&base.parse()?).await?;
        companion.as_ref()
    } else {
        repo.as_ref()
    };

    let config: ModelConfig = files::json(source, "config.json").await?;

    #[cfg(feature = "audio")]
    if config.is_cnn8rnn_audio_classification() {
        return cnn8rnn::load(id, repo.as_ref()).await;
    }

    #[cfg(feature = "audio")]
    if config.is_cnn14_audio_captioning() {
        return audiocap::load(id, data_source).await;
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
        ModelType::Qwen2 => qwen2::load(id, data_source).await?,
        ModelType::Qwen3 => qwen3::load(id, data_source).await?,
        ModelType::Gemma3Text => embeddinggemma::load(id, repo.as_ref()).await?,
        #[cfg(feature = "audio")]
        ModelType::Whisper => whisper::load(id, repo.as_ref()).await?,
        #[cfg(feature = "audio")]
        ModelType::ParlerTTS => parler::load(id, data_source).await?,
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

    Ok(loaded)
}
