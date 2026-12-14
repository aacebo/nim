use candle_core::Tensor;
use candle_transformers::models::qwen3::Config;

use nim_ai::{Embed, EmbedMode, EmbedOptions, Model, Repository};

pub struct Qwen3Embedder {
    max_position_embeddings: usize,
    dimensions: usize,
    model: candle_transformers::models::qwen3::Model,
}

impl Qwen3Embedder {
    pub async fn new(repo: &dyn Repository, device: &candle_core::Device) -> nim_error::Result<Self> {
        let config: Config = crate::files::json(repo, "config.json").await?;
        let vars = crate::files::vars(repo, device).await?;
        let vars = if vars.contains_tensor("embed_tokens.weight") {
            vars.rename_f(|name: &str| name.strip_prefix("model.").unwrap_or(name).to_string())
        } else {
            vars
        };

        Ok(Self {
            max_position_embeddings: config.max_position_embeddings,
            dimensions: config.hidden_size,
            model: candle_transformers::models::qwen3::Model::new(&config, vars)?,
        })
    }
}

impl Embed for Qwen3Embedder {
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
            let dimensions = options.dimensions.unwrap_or(self.dimensions);

            if !(32..=self.dimensions).contains(&dimensions) {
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
                        "Instruct: {}\nQuery: {text}",
                        options
                            .instruction
                            .as_deref()
                            .unwrap_or("Given a web search query, retrieve relevant passages that answer the query")
                    ),
                    EmbedMode::Document => text.to_string(),
                };

                let encoding = tokenizer.encode(text, true).map_err(nim_error::Diagnostic::message)?;
                let length = encoding.get_ids().len();

                if length == 0 {
                    return Err(nim_error::Diagnostic::message("embedding input has no tokens"));
                }

                let ids = Tensor::new(encoding.get_ids(), model.device())?.unsqueeze(0)?;
                let mut network = self.model.clone();
                let hidden = network.forward(&ids, 0)?;
                let vector = hidden.narrow(1, length - 1, 1)?;
                let mut vector = vector.flatten_all()?.to_vec1::<f32>()?;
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
