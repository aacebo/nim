use burn::tensor::{Int, Tensor};

use nim_ai::{Embed, EmbedMode, EmbedOptions, Forward, Model, Pooling};

use super::config::BertConfig;
use super::model::Bert;

pub struct BertEmbedder {
    bert: Bert,
    pooling: Pooling,
    max_position_embeddings: usize,
    tool_retrieval: bool,
}

impl BertEmbedder {
    pub fn pooling(mut self, pooling: Pooling) -> Self {
        self.pooling = pooling;
        self
    }

    pub fn tool_retrieval(mut self) -> Self {
        self.tool_retrieval = true;
        self
    }

    pub fn forward(&self, ids: &Tensor<2, Int>, mask: &Tensor<2, Int>) -> nim_error::Result<Tensor<2>> {
        let hidden = self.bert.forward(ids, mask)?;
        normalize(&pool(&hidden, mask, self.pooling)?)
    }

    pub fn new(weights: &crate::weights::Weights, device: burn::tensor::Device, config: &BertConfig) -> nim_error::Result<Self> {
        Ok(Self {
            bert: Bert::new(weights, device, config)?,
            pooling: Pooling::Mean,
            max_position_embeddings: config.max_position_embeddings,
            tool_retrieval: false,
        })
    }
}

impl Forward for BertEmbedder {
    type Input = (Tensor<2, Int>, Tensor<2, Int>);
    type Output = Tensor<2>;

    fn forward(&self, (ids, mask): Self::Input) -> nim_error::Result<Self::Output> {
        self.forward(&ids, &mask)
    }
}

impl Embed for BertEmbedder {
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

            if options.dimensions.is_some() {
                return Err(nim_error::Diagnostic::message("unsupported embedding dimensions"));
            }

            if !self.tool_retrieval && options != &EmbedOptions::default() {
                return Err(nim_error::Diagnostic::message("model does not support embedding options"));
            }

            let text = input
                .iter()
                .map(|bytes| std::str::from_utf8(bytes).map_err(nim_error::Diagnostic::from))
                .collect::<Result<Vec<_>, _>>()?;

            if text.is_empty() {
                return Ok(Vec::new());
            }

            let encodings = if self.tool_retrieval {
                let mut tokenizer = model.tokenizer()?.clone();
                tokenizer.with_padding(None);
                tokenizer
                    .with_truncation(Some(tokenizers::TruncationParams {
                        max_length: self.max_position_embeddings,
                        ..Default::default()
                    }))
                    .map_err(nim_error::Diagnostic::message)?;
                let values = text
                    .iter()
                    .map(|text| match options.mode {
                        EmbedMode::Query => format!(
                            "{}{text}",
                            options
                                .instruction
                                .as_deref()
                                .unwrap_or("Represent this sentence for searching relevant passages: ")
                        ),
                        _ => text.to_string(),
                    })
                    .collect::<Vec<_>>();
                tokenizer.encode_batch(values, true).map_err(nim_error::Diagnostic::message)?
            } else {
                model
                    .tokenizer()?
                    .encode_batch(text, true)
                    .map_err(nim_error::Diagnostic::message)?
            };

            let hidden = self.bert.forward_encodings(&encodings)?;
            let width = encodings.iter().map(|encoding| encoding.get_ids().len()).max().unwrap_or(0);
            let mut mask = Vec::with_capacity(encodings.len() * width);

            for encoding in &encodings {
                mask.extend(encoding.get_attention_mask().iter().map(|value| i64::from(*value)));
                mask.extend(std::iter::repeat_n(0, width - encoding.get_ids().len()));
            }

            let mask = Tensor::<2, Int>::from_data(burn::tensor::TensorData::new(mask, [encodings.len(), width]), model.device());
            let output = normalize(&pool(&hidden, &mask, self.pooling)?)?;
            let [_, width] = output.dims();
            let values = output
                .try_into_data()
                .map_err(nim_error::Diagnostic::message)?
                .try_to_vec::<f32>()
                .map_err(nim_error::Diagnostic::message)?;
            Ok(values.chunks_exact(width).map(|row| row.to_vec()).collect())
        })
    }
}

fn pool(hidden: &Tensor<3>, mask: &Tensor<2, Int>, pooling: Pooling) -> nim_error::Result<Tensor<2>> {
    let [batch, seq, width] = hidden.dims();

    match pooling {
        Pooling::Mean => {
            let mask = mask.clone().float().unsqueeze_dim::<3>(2);
            let summed = (hidden.clone() * mask.clone()).sum_dim(1).squeeze_dim::<2>(1);
            let counts = mask.sum_dim(1).squeeze_dim::<2>(1);
            Ok(summed / counts)
        }

        Pooling::Cls => Ok(hidden.clone().slice([0..batch, 0..1, 0..width]).squeeze_dim::<2>(1)),
        Pooling::Max | Pooling::LastToken => {
            let masks = mask
                .clone()
                .try_into_data()
                .map_err(nim_error::Diagnostic::message)?
                .try_to_vec_as::<i64>()
                .map_err(nim_error::Diagnostic::message)?;
            let mut vectors = Vec::with_capacity(batch);

            for (row, values) in masks.chunks_exact(seq).enumerate() {
                let indices = values
                    .iter()
                    .enumerate()
                    .filter_map(|(index, value)| (*value != 0).then_some(index as u32))
                    .collect::<Vec<_>>();

                if indices.is_empty() {
                    return Err(nim_error::Diagnostic::message("embedding input has no tokens"));
                }

                let hidden = hidden.clone().slice([row..row + 1, 0..seq, 0..width]);
                let vector = if pooling == Pooling::Max {
                    let row_mask = mask.clone().slice([row..row + 1, 0..seq]).equal_elem(0).unsqueeze_dim::<3>(2);
                    hidden.mask_fill(row_mask, f32::NEG_INFINITY).max_dim(1).squeeze_dim::<2>(1)
                } else {
                    let index = *indices.last().expect("indices is not empty") as usize;
                    hidden.slice([0..1, index..index + 1, 0..width]).squeeze_dim::<2>(1)
                };

                vectors.push(vector);
            }

            Ok(Tensor::cat(vectors, 0))
        }
    }
}

fn normalize(v: &Tensor<2>) -> nim_error::Result<Tensor<2>> {
    let norm = burn::tensor::linalg::vector_norm(v.clone(), 2.0, 1);
    let values = norm
        .clone()
        .try_into_data()
        .map_err(nim_error::Diagnostic::message)?
        .try_to_vec_as::<f32>()
        .map_err(nim_error::Diagnostic::message)?;

    if values.iter().any(|value| !value.is_finite() || *value <= 0.0) {
        return Err(nim_error::Diagnostic::message("invalid embedding norm"));
    }

    Ok(v.clone() / norm)
}
