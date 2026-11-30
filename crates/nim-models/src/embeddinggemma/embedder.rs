use candle_core::Tensor;

use nim_ai::{Context, Embed, EmbedMode, EmbedOptions, resources::Repository};

use super::model;

pub struct EmbeddingGemmaEmbedder {
    max_position_embeddings: usize,
    model: model::EmbeddingGemmaModel,
    dense: Vec<candle_nn::Linear>,
}

impl EmbeddingGemmaEmbedder {
    pub async fn new(repo: &dyn Repository, device: &candle_core::Device) -> nim_error::Result<Self> {
        let config: model::EmbeddingGemmaConfig = crate::files::json(repo, "config.json").await?;
        let vars = crate::files::vars(repo, device).await?;
        let vars = if vars.contains_tensor("embed_tokens.weight") {
            vars.rename_f(|name: &str| name.strip_prefix("model.").unwrap_or(name).to_string())
        } else {
            vars
        };

        let mut dense = Vec::new();

        for path in ["2_Dense", "3_Dense"] {
            #[derive(serde::Deserialize)]
            struct DenseConfig {
                in_features: usize,
                out_features: usize,
                bias: bool,
            }

            let config: DenseConfig = crate::files::json(repo, &format!("{path}/config.json")).await?;
            let file = crate::files::resolve(repo, &format!("{path}/model.safetensors")).await?;
            let vars = unsafe { candle_nn::VarBuilder::from_mmaped_safetensors(&[file], candle_core::DType::F32, device) }?;
            dense.push(candle_nn::linear_b(
                config.in_features,
                config.out_features,
                config.bias,
                vars.pp("linear"),
            )?);
        }

        Ok(Self {
            max_position_embeddings: config.max_position_embeddings,
            model: model::EmbeddingGemmaModel::new(false, &config, vars)?,
            dense,
        })
    }
}

impl Embed for EmbeddingGemmaEmbedder {
    fn embed<'a>(
        &'a self,
        ctx: &'a Context<'_>,
        input: &'a [&'a [u8]],
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move { self.embed_with(ctx, input, &EmbedOptions::default()).await })
    }

    fn embed_with<'a>(
        &'a self,
        ctx: &'a Context<'_>,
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
            let mut tokenizer = ctx.tokenizer()?.clone();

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

                let ids = Tensor::new(encoding.get_ids(), ctx.device())?.unsqueeze(0)?;
                let mut model = self.model.clone();
                let hidden = model.forward(&ids, 0)?;
                let mut vector = hidden.mean(1)?;

                for dense in &self.dense {
                    vector = vector.apply(dense)?;
                }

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
