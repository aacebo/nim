use nim_ai::{Embed, EmbedMode, EmbedOptions, Model, Repository};

use super::config::EmbeddingGemmaConfig;
use super::model::GemmaModel;

pub struct EmbeddingGemmaEmbedder {
    max_position_embeddings: usize,
    model: GemmaModel,
}

impl EmbeddingGemmaEmbedder {
    pub async fn new(
        repo: &dyn Repository,
        weights: crate::weights::Weights,
        device: burn::tensor::Device,
        precision: Option<burn::tensor::DType>,
    ) -> nim_error::Result<Self> {
        let config: EmbeddingGemmaConfig = crate::files::json(repo, "config.json").await?;
        let max_position_embeddings = config.max_position_embeddings;
        let model = GemmaModel::new(repo, weights, device, precision, config).await?;

        Ok(Self {
            max_position_embeddings,
            model,
        })
    }
}

impl Embed for EmbeddingGemmaEmbedder {
    fn embed<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move { self.embed_with(model, input, &EmbedOptions::default()).await })
    }

    fn embed_with<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: &'a EmbedOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move {
            options.validate()?;
            let dimensions = options.dimensions.unwrap_or(768);

            if ![128, 256, 512, 768].contains(&dimensions) {
                return Err(nim_error::Diagnostic::message("unsupported embedding dimensions"));
            }

            let text = input
                .iter()
                .map(|bytes| std::str::from_utf8(bytes).map_err(nim_error::Diagnostic::from))
                .collect::<Result<Vec<_>, _>>()?;
            let mut tokenizer = model.tokenizer()?.clone();

            tokenizer.with_padding(None);
            tokenizer
                .with_truncation(Some(tokenizers::TruncationParams {
                    max_length: self.max_position_embeddings,
                    ..Default::default()
                }))
                .map_err(nim_error::Diagnostic::message)?;

            let mut output = Vec::with_capacity(text.len());

            for text in text {
                let text = match options.mode {
                    EmbedMode::Raw => text.to_string(),
                    EmbedMode::Query => format!(
                        "task: {} | query: {text}",
                        options.instruction.as_deref().unwrap_or("search result")
                    ),
                    EmbedMode::Document => format!("title: none | text: {text}"),
                };

                let encoding = tokenizer.encode(text, true).map_err(nim_error::Diagnostic::message)?;
                let length = encoding.get_ids().len();

                if length == 0 {
                    return Err(nim_error::Diagnostic::message("embedding input has no tokens"));
                }

                let mut vector = self.model.forward(encoding.get_ids())?;
                vector.truncate(dimensions);
                let norm = vector.iter().map(|v| v * v).sum::<f32>().sqrt();

                if !norm.is_finite() || norm == 0.0 {
                    return Err(nim_error::Diagnostic::message("invalid embedding norm"));
                }

                for value in &mut vector {
                    *value /= norm;
                }

                output.push(vector);
            }

            Ok(output)
        })
    }
}
