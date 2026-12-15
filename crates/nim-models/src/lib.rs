use nim_ai::{Architecture, Model, ModelConfig, ModelId, ModelType};

pub use bf16_storage::StoredWeight;
pub use weights::Weights;

pub const DEFAULT_MAX_TOKENS: usize = 1024;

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

#[tracing::instrument(skip(id, data_source))]
pub async fn load(id: &ModelId, data_source: &dyn nim_ai::DataSource) -> nim_error::Result<Model> {
    let (source_id, _) = qwen::source_id(id)?;
    tracing::info!(target: "nim_ai::models", model = %id.name(), source = %source_id.name(), "loading model");
    let started = std::time::Instant::now();
    let repo = data_source.load(&source_id).await?;
    let source = repo.as_ref();

    let config: ModelConfig = files::json(source, "config.json").await?;

    #[cfg(feature = "audio")]
    if config.is_cnn8rnn_audio_classification() {
        let loaded = cnn8rnn::load(id, data_source).await?;
        tracing::info!(target: "nim_ai::models", model = %id.name(), elapsed_seconds = started.elapsed().as_secs(), "model loaded");
        return Ok(loaded);
    }

    #[cfg(feature = "audio")]
    if config.is_cnn14_audio_captioning() {
        let loaded = audiocap::load(id, data_source).await?;
        tracing::info!(target: "nim_ai::models", model = %id.name(), elapsed_seconds = started.elapsed().as_secs(), "model loaded");
        return Ok(loaded);
    }

    let loaded = match config.model_type {
        ModelType::Bert | ModelType::Roberta => bert::load(id, data_source).await?,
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
            bert::load(id, data_source).await?
        }

        ModelType::Bart => bart::load(id, data_source).await?,
        ModelType::DistilBert => distilbert::load(id, data_source).await?,
        ModelType::Qwen2 => qwen2::load(id, data_source).await?,
        ModelType::Qwen3 => qwen3::load(id, data_source).await?,
        ModelType::Gemma3Text => embeddinggemma::load(id, data_source).await?,
        #[cfg(feature = "audio")]
        ModelType::Whisper => whisper::load(id, data_source).await?,
        #[cfg(feature = "audio")]
        ModelType::ParlerTTS => parler::load(id, data_source).await?,
        #[cfg(feature = "vision")]
        ModelType::MobileNetV2 => mobilenet::load(id, data_source).await?,
        #[cfg(feature = "vision")]
        ModelType::Detr => detr::load(id, data_source).await?,
        #[cfg(feature = "vision")]
        ModelType::Git => git::load(id, data_source).await?,
        other => {
            return Err(nim_error::Diagnostic::message(format!(
                "{id} has unsupported architecture `{other}`"
            )));
        }
    };

    tracing::info!(target: "nim_ai::models", model = %id.name(), elapsed_seconds = started.elapsed().as_secs(), "model loaded");
    Ok(loaded)
}

#[cfg(feature = "audio")]
mod audio;
mod bf16_storage;
mod decoder;
mod encoder;
mod files;
mod weights;
