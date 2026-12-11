use candle_core::{DType, IndexOp, Tensor};
use candle_nn::VarBuilder;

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
    pub fn new(vars: VarBuilder, config: &BertConfig) -> nim_error::Result<Self> {
        Ok(Self {
            bert: Bert::new(vars, config)?,
            pooling: Pooling::Mean,
            max_position_embeddings: config.max_position_embeddings,
            tool_retrieval: false,
        })
    }

    pub fn pooling(mut self, pooling: Pooling) -> Self {
        self.pooling = pooling;
        self
    }

    pub fn tool_retrieval(mut self) -> Self {
        self.tool_retrieval = true;
        self
    }

    pub fn forward(&self, ids: &Tensor, mask: &Tensor) -> nim_error::Result<Tensor> {
        let hidden = self.bert.forward(ids, mask)?;
        normalize(&pool(&hidden, mask, self.pooling)?)
    }
}

impl Forward for BertEmbedder {
    type Input = (Tensor, Tensor);
    type Output = Tensor;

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

            let batch = if self.tool_retrieval {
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
                let encodings = tokenizer.encode_batch(values, true).map_err(nim_error::Diagnostic::message)?;
                nim_ai::Batch::new(encodings, model.device())?
            } else {
                model.encode(&text)?
            };
            Ok(self.forward(&batch.ids, &batch.mask)?.to_vec2::<f32>()?)
        })
    }
}

fn pool(hidden: &Tensor, mask: &Tensor, pooling: Pooling) -> nim_error::Result<Tensor> {
    match pooling {
        Pooling::Mean => {
            let mask = mask.to_dtype(DType::F32).and_then(|mask| mask.unsqueeze(2))?;
            let summed = hidden.broadcast_mul(&mask).and_then(|v| v.sum(1))?;
            let counts = mask.sum(1)?;
            Ok(summed.broadcast_div(&counts)?)
        }
        Pooling::Cls => Ok(hidden.i((.., 0, ..))?),
        Pooling::Max | Pooling::LastToken => {
            let masks = mask.to_device(&candle_core::Device::Cpu)?.to_vec2::<u32>()?;
            let mut vectors = Vec::with_capacity(masks.len());

            for (row, mask) in masks.iter().enumerate() {
                let indices = mask
                    .iter()
                    .enumerate()
                    .filter_map(|(index, value)| (*value != 0).then_some(index as u32))
                    .collect::<Vec<_>>();

                if indices.is_empty() {
                    return Err(nim_error::Diagnostic::message("embedding input has no tokens"));
                }

                let hidden = hidden.i(row)?;
                let vector = if pooling == Pooling::Max {
                    hidden
                        .index_select(&Tensor::new(indices.as_slice(), hidden.device())?, 0)?
                        .max(0)?
                } else {
                    hidden.i(*indices.last().expect("indices is not empty") as usize)?
                };
                vectors.push(vector);
            }

            Ok(Tensor::stack(&vectors, 0)?)
        }
    }
}

fn normalize(v: &Tensor) -> nim_error::Result<Tensor> {
    let norm = v.sqr().and_then(|v| v.sum_keepdim(1)).and_then(|v| v.sqrt())?;
    Ok(v.broadcast_div(&norm)?)
}
