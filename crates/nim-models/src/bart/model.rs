use burn::tensor::{Device, Int, Tensor, TensorData, activation, module};

use crate::bf16_storage::StoredWeight;
use crate::decoder::DecoderLinear;
use crate::encoder::{EncoderLinear, EncoderNorm, as_f32};
use crate::weights::Weights;

use super::config::{Activation, BartConfig};

#[derive(Debug, Clone)]
pub struct Bart {
    encoder: BartEncoder,
    decoder: BartDecoder,
    head: BartHead,
    device: Device,
}

#[derive(Clone, Debug)]
pub struct BartEncoder {
    device: Device,
    tokens: StoredWeight<2>,
    positions: StoredWeight<2>,
    norm: EncoderNorm,
    layers: Vec<BartEncoderLayer>,
    scale: f32,
}

#[derive(Clone, Debug)]
pub struct BartDecoder {
    device: Device,
    tokens: StoredWeight<2>,
    positions: StoredWeight<2>,
    norm: EncoderNorm,
    layers: Vec<BartDecoderLayer>,
    scale: f32,
}

pub struct BartClassifierHead {
    device: Device,
    dense: Option<EncoderLinear>,
    classifier: EncoderLinear,
}

pub fn token_name<'a>(weights: &Weights, preferred: &'a str) -> nim_error::Result<&'a str> {
    for name in [
        preferred,
        "model.shared",
        "model.encoder.embed_tokens",
        "model.decoder.embed_tokens",
    ] {
        if weights.contains(&format!("{name}.weight")) {
            return Ok(name);
        }
    }

    Err(nim_error::Diagnostic::message("BART token embeddings are missing"))
}

#[derive(Clone, Debug)]
struct BartHead {
    device: Device,
    projection: DecoderLinear,
    bias: Option<StoredWeight<2>>,
}

#[derive(Clone, Debug)]
struct BartEncoderLayer {
    attention: BartAttention,
    attention_norm: EncoderNorm,
    first: EncoderLinear,
    second: EncoderLinear,
    norm: EncoderNorm,
    activation: Activation,
}

#[derive(Clone, Debug)]
struct BartDecoderLayer {
    attention: BartAttention,
    attention_norm: EncoderNorm,
    cross_attention: BartAttention,
    cross_norm: EncoderNorm,
    first: EncoderLinear,
    second: EncoderLinear,
    norm: EncoderNorm,
    activation: Activation,
}

#[derive(Clone, Debug)]
struct BartAttention {
    query: EncoderLinear,
    key: EncoderLinear,
    value: EncoderLinear,
    output: EncoderLinear,
    heads: usize,
    decoder: bool,
    cache: Option<(Tensor<4>, Tensor<4>)>,
    cross_cache: Option<(Tensor<4>, Tensor<4>)>,
}

impl Bart {
    pub fn new(weights: &Weights, config: &BartConfig, device: Device) -> nim_error::Result<Self> {
        if config.vocab_size == 0
            || config.decoder_start_token_id as usize >= config.vocab_size
            || config.eos_token_id as usize >= config.vocab_size
            || config.forced_bos_token_id.is_some_and(|id| id as usize >= config.vocab_size)
            || config.forced_eos_token_id.is_some_and(|id| id as usize >= config.vocab_size)
        {
            return Err(nim_error::Diagnostic::message("invalid BART generation token configuration"));
        }

        let tokens = token_name(weights, "model.decoder.embed_tokens")?;

        Ok(Self {
            encoder: BartEncoder::new(weights, config, device.clone(), tokens)?,
            decoder: BartDecoder::new(weights, config, device.clone(), tokens)?,
            head: BartHead::new(weights, config, device.clone(), tokens)?,
            device,
        })
    }

    pub fn encode(&mut self, input: Tensor<2, Int>) -> nim_error::Result<Tensor<3>> {
        self.encoder.forward(input)
    }

    pub fn decode(&mut self, input: Tensor<2, Int>, encoded: Tensor<3>, offset: usize) -> nim_error::Result<Tensor<3>> {
        let seq = input.dims()[1];
        let mask = (0..seq)
            .flat_map(|i| (0..seq).map(move |j| if j > i { f32::NEG_INFINITY } else { 0.0 }))
            .collect();
        let mask = Tensor::from_data(TensorData::new(mask, [seq, seq]), &self.device);
        self.head.forward(self.decoder.forward(input, Some(encoded), offset, mask)?)
    }

    pub fn reset_kv_cache(&mut self) {
        self.decoder.reset_kv_cache();
    }

    pub fn reorder_kv_cache(&mut self, beams: &[u32]) -> nim_error::Result<()> {
        self.decoder.reorder_kv_cache(beams)
    }
}

impl BartEncoder {
    pub fn new(weights: &Weights, config: &BartConfig, device: Device, tokens: &str) -> nim_error::Result<Self> {
        validate(config)?;
        let mut layers = Vec::with_capacity(config.encoder_layers);

        for index in 0..config.encoder_layers {
            layers.push(BartEncoderLayer::new(
                weights,
                config,
                &format!("model.encoder.layers.{index}"),
            )?);
        }

        Ok(Self {
            device,
            tokens: weights.parameter(&format!("{tokens}.weight"), [config.vocab_size, config.d_model], true)?,
            positions: weights.parameter(
                "model.encoder.embed_positions.weight",
                [config.max_position_embeddings + 2, config.d_model],
                true,
            )?,
            norm: EncoderNorm::new(weights, "model.encoder.layernorm_embedding", config.d_model, 1e-5)?,
            layers,
            scale: if config.scale_embedding {
                (config.d_model as f32).sqrt()
            } else {
                1.0
            },
        })
    }

    pub fn forward(&mut self, input: Tensor<2, Int>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq] = input.dims();
        let ids = input
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec_as::<i64>()
            .map_err(nim_error::Diagnostic::message)?
            .into_iter()
            .map(u32::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        let mut hidden = embed(
            &self.device,
            &self.tokens,
            &self.positions,
            &self.norm,
            self.scale,
            &ids,
            batch,
            seq,
            0,
        )?;

        for layer in &mut self.layers {
            hidden = layer.forward(hidden)?;
        }

        Ok(hidden)
    }
}

impl BartDecoder {
    pub fn new(weights: &Weights, config: &BartConfig, device: Device, tokens: &str) -> nim_error::Result<Self> {
        validate(config)?;
        let mut layers = Vec::with_capacity(config.decoder_layers);

        for index in 0..config.decoder_layers {
            layers.push(BartDecoderLayer::new(
                weights,
                config,
                &format!("model.decoder.layers.{index}"),
            )?);
        }

        Ok(Self {
            device,
            tokens: weights.parameter(&format!("{tokens}.weight"), [config.vocab_size, config.d_model], true)?,
            positions: weights.parameter(
                "model.decoder.embed_positions.weight",
                [config.max_position_embeddings + 2, config.d_model],
                true,
            )?,
            norm: EncoderNorm::new(weights, "model.decoder.layernorm_embedding", config.d_model, 1e-5)?,
            layers,
            scale: if config.scale_embedding {
                (config.d_model as f32).sqrt()
            } else {
                1.0
            },
        })
    }

    /// Call `reset_kv_cache` before decoding with a different encoder input.
    pub fn forward(
        &mut self,
        input: Tensor<2, Int>,
        encoder: Option<Tensor<3>>,
        offset: usize,
        attention_mask: Tensor<2>,
    ) -> nim_error::Result<Tensor<3>> {
        let result = self.forward_inner(input, encoder, offset, attention_mask);

        if result.is_err() {
            self.reset_kv_cache();
        }

        result
    }

    pub fn reset_kv_cache(&mut self) {
        for layer in &mut self.layers {
            layer.attention.cache = None;
            layer.cross_attention.cross_cache = None;
        }
    }

    pub fn reorder_kv_cache(&mut self, values: &[u32]) -> nim_error::Result<()> {
        if values.is_empty()
            || self.layers.iter().any(|layer| {
                [&layer.attention.cache, &layer.cross_attention.cross_cache]
                    .into_iter()
                    .flatten()
                    .any(|(key, value)| key.dims() != value.dims() || values.iter().any(|index| *index as usize >= key.dims()[0]))
            })
        {
            return Err(nim_error::Diagnostic::message("invalid BART cache reorder indices"));
        }

        let indices = Tensor::<1, Int>::from_data(
            TensorData::new(values.iter().map(|value| *value as i64).collect(), [values.len()]),
            &self.device,
        );

        for layer in &mut self.layers {
            if let Some((key, value)) = layer.attention.cache.take() {
                layer.attention.cache = Some((key.select(0, indices.clone()), value.select(0, indices.clone())));
            }

            if let Some((key, value)) = layer.cross_attention.cross_cache.take() {
                layer.cross_attention.cross_cache = Some((key.select(0, indices.clone()), value.select(0, indices.clone())));
            }
        }

        Ok(())
    }

    fn forward_inner(
        &mut self,
        input: Tensor<2, Int>,
        encoder: Option<Tensor<3>>,
        offset: usize,
        attention_mask: Tensor<2>,
    ) -> nim_error::Result<Tensor<3>> {
        let [batch, seq] = input.dims();

        if seq.checked_add(offset).is_none()
            || self.layers.iter().any(|layer| match &layer.attention.cache {
                Some((key, value)) => key.dims() != value.dims() || key.dims()[0] != batch || key.dims()[2] != offset,
                None => offset != 0,
            })
            || self
                .layers
                .iter()
                .any(|layer| match (&layer.cross_attention.cross_cache, &encoder) {
                    (Some((key, value)), Some(encoder)) => {
                        key.dims() != value.dims() || key.dims()[0] != batch || key.dims()[2] != encoder.dims()[1]
                    }
                    _ => false,
                })
            || encoder
                .as_ref()
                .is_some_and(|value| value.dims()[0] != batch || value.dims()[2] != self.tokens.dims()[1])
        {
            return Err(nim_error::Diagnostic::message("invalid BART decoder cache or input"));
        }

        let ids = input
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec_as::<i64>()
            .map_err(nim_error::Diagnostic::message)?
            .into_iter()
            .map(u32::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        let mut hidden = embed(
            &self.device,
            &self.tokens,
            &self.positions,
            &self.norm,
            self.scale,
            &ids,
            batch,
            seq,
            offset,
        )?;
        let [rows, cols] = attention_mask.dims();

        if rows != seq || (cols != seq && cols != seq + offset) {
            return Err(nim_error::Diagnostic::message("invalid BART attention mask"));
        }

        let values = attention_mask
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)?;
        let mut mask = Vec::with_capacity(seq * (seq + offset));

        for row in values.chunks_exact(cols) {
            if cols == seq {
                mask.extend(std::iter::repeat_n(0.0, offset));
            }

            mask.extend_from_slice(row);
        }

        let mask = Tensor::<4>::from_data(TensorData::new(mask, [1, 1, seq, seq + offset]), &self.device);

        for layer in &mut self.layers {
            hidden = layer.forward(hidden, encoder.clone(), &mask)?;
        }

        Ok(hidden)
    }
}

impl BartHead {
    fn new(weights: &Weights, config: &BartConfig, device: Device, tokens: &str) -> nim_error::Result<Self> {
        Ok(Self {
            device,
            projection: DecoderLinear::new(weights, tokens, config.d_model, config.vocab_size, false)?,
            bias: if weights.contains("final_logits_bias") {
                Some(weights.parameter("final_logits_bias", [1, config.vocab_size], false)?)
            } else {
                None
            },
        })
    }

    fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let mut output = self.projection.forward(input.to_device(&self.device))?;

        if let Some(bias) = &self.bias {
            output = output + as_f32(bias.value()?).unsqueeze_dim::<3>(0);
        }

        Ok(output)
    }
}

impl BartClassifierHead {
    pub fn new(weights: &Weights, config: &BartConfig, device: Device) -> nim_error::Result<Self> {
        let labels = config.labels()?.len();
        let dense = if weights.contains("classification_head.dense.weight") {
            Some(EncoderLinear::new(
                weights,
                "classification_head.dense",
                config.d_model,
                config.d_model,
            )?)
        } else {
            None
        };

        let name = if dense.is_some() {
            "classification_head.out_proj"
        } else {
            "classifier"
        };

        Ok(Self {
            device,
            dense,
            classifier: EncoderLinear::new(weights, name, config.d_model, labels)?,
        })
    }

    pub fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let mut hidden = input.to_device(&self.device);

        if let Some(dense) = &self.dense {
            hidden = activation::tanh(dense.forward(hidden)?);
        }

        self.classifier.forward(hidden)
    }
}

impl BartEncoderLayer {
    fn new(weights: &Weights, config: &BartConfig, name: &str) -> nim_error::Result<Self> {
        Ok(Self {
            attention: BartAttention::new(
                weights,
                &format!("{name}.self_attn"),
                config.d_model,
                config.encoder_attention_heads,
                false,
            )?,
            attention_norm: EncoderNorm::new(weights, &format!("{name}.self_attn_layer_norm"), config.d_model, 1e-5)?,
            first: EncoderLinear::new(weights, &format!("{name}.fc1"), config.d_model, config.encoder_ffn_dim)?,
            second: EncoderLinear::new(weights, &format!("{name}.fc2"), config.encoder_ffn_dim, config.d_model)?,
            norm: EncoderNorm::new(weights, &format!("{name}.final_layer_norm"), config.d_model, 1e-5)?,
            activation: config.activation_function,
        })
    }

    fn forward(&mut self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let hidden = self
            .attention_norm
            .forward(self.attention.forward(input.clone(), None, None)? + input)?;
        let ff = self
            .second
            .forward(activate(self.first.forward(hidden.clone())?, self.activation))?;
        self.norm.forward(ff + hidden)
    }
}

impl BartDecoderLayer {
    fn new(weights: &Weights, config: &BartConfig, name: &str) -> nim_error::Result<Self> {
        Ok(Self {
            attention: BartAttention::new(
                weights,
                &format!("{name}.self_attn"),
                config.d_model,
                config.decoder_attention_heads,
                true,
            )?,
            attention_norm: EncoderNorm::new(weights, &format!("{name}.self_attn_layer_norm"), config.d_model, 1e-5)?,
            cross_attention: BartAttention::new(
                weights,
                &format!("{name}.encoder_attn"),
                config.d_model,
                config.decoder_attention_heads,
                true,
            )?,
            cross_norm: EncoderNorm::new(weights, &format!("{name}.encoder_attn_layer_norm"), config.d_model, 1e-5)?,
            first: EncoderLinear::new(weights, &format!("{name}.fc1"), config.d_model, config.decoder_ffn_dim)?,
            second: EncoderLinear::new(weights, &format!("{name}.fc2"), config.decoder_ffn_dim, config.d_model)?,
            norm: EncoderNorm::new(weights, &format!("{name}.final_layer_norm"), config.d_model, 1e-5)?,
            activation: config.activation_function,
        })
    }

    fn forward(&mut self, input: Tensor<3>, encoder: Option<Tensor<3>>, mask: &Tensor<4>) -> nim_error::Result<Tensor<3>> {
        let hidden = self
            .attention_norm
            .forward(self.attention.forward(input.clone(), None, Some(mask))? + input)?;
        let hidden = if let Some(encoder) = encoder {
            self.cross_norm
                .forward(self.cross_attention.forward(hidden.clone(), Some(encoder), None)? + hidden)?
        } else {
            hidden
        };

        let ff = self
            .second
            .forward(activate(self.first.forward(hidden.clone())?, self.activation))?;
        self.norm.forward(ff + hidden)
    }
}

impl BartAttention {
    fn new(weights: &Weights, name: &str, hidden: usize, heads: usize, decoder: bool) -> nim_error::Result<Self> {
        Ok(Self {
            query: EncoderLinear::new(weights, &format!("{name}.q_proj"), hidden, hidden)?,
            key: EncoderLinear::new(weights, &format!("{name}.k_proj"), hidden, hidden)?,
            value: EncoderLinear::new(weights, &format!("{name}.v_proj"), hidden, hidden)?,
            output: EncoderLinear::new(weights, &format!("{name}.out_proj"), hidden, hidden)?,
            heads,
            decoder,
            cache: None,
            cross_cache: None,
        })
    }

    fn forward(
        &mut self,
        input: Tensor<3>,
        encoder: Option<Tensor<3>>,
        mask: Option<&Tensor<4>>,
    ) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, hidden] = input.dims();
        let head_dim = hidden / self.heads;
        let query = self
            .query
            .forward(input.clone())?
            .reshape([batch, seq, self.heads, head_dim])
            .swap_dims(1, 2);
        let (key, value) = if let Some(encoder) = encoder {
            match &self.cross_cache {
                Some((key, value)) => (key.clone(), value.clone()),
                None => {
                    let length = encoder.dims()[1];
                    let key = self
                        .key
                        .forward(encoder.clone())?
                        .reshape([batch, length, self.heads, head_dim])
                        .swap_dims(1, 2);
                    let value = self
                        .value
                        .forward(encoder)?
                        .reshape([batch, length, self.heads, head_dim])
                        .swap_dims(1, 2);
                    self.cross_cache = Some((key.clone(), value.clone()));
                    (key, value)
                }
            }
        } else {
            let key = self
                .key
                .forward(input.clone())?
                .reshape([batch, seq, self.heads, head_dim])
                .swap_dims(1, 2);
            let value = self
                .value
                .forward(input)?
                .reshape([batch, seq, self.heads, head_dim])
                .swap_dims(1, 2);

            if self.decoder {
                let (key, value) = match self.cache.take() {
                    Some((previous_key, previous_value)) => (
                        Tensor::cat(vec![previous_key, key], 2),
                        Tensor::cat(vec![previous_value, value], 2),
                    ),
                    None => (key, value),
                };

                self.cache = Some((key.clone(), value.clone()));
                (key, value)
            } else {
                (key, value)
            }
        };

        let mut scores = query.matmul(key.swap_dims(2, 3)) / (head_dim as f32).sqrt();

        if let Some(mask) = mask {
            scores = scores + mask.clone();
        }

        let context = activation::softmax(scores, 3)
            .matmul(value)
            .swap_dims(1, 2)
            .reshape([batch, seq, hidden]);
        self.output.forward(context)
    }
}

fn validate(config: &BartConfig) -> nim_error::Result<()> {
    if config.encoder_attention_heads == 0
        || config.decoder_attention_heads == 0
        || !config.d_model.is_multiple_of(config.encoder_attention_heads)
        || !config.d_model.is_multiple_of(config.decoder_attention_heads)
    {
        return Err(nim_error::Diagnostic::message("invalid BART attention configuration"));
    }

    Ok(())
}

fn activate(input: Tensor<3>, activation_fn: Activation) -> Tensor<3> {
    match activation_fn {
        Activation::Gelu => activation::gelu(input),
        Activation::NewGelu | Activation::GeluPytorchTanh => activation::gelu_approximate(input),
        Activation::Relu => activation::relu(input),
        Activation::Silu | Activation::Swish => activation::silu(input),
    }
}

fn embed(
    device: &Device,
    tokens: &StoredWeight<2>,
    positions: &StoredWeight<2>,
    norm: &EncoderNorm,
    scale: f32,
    ids: &[u32],
    batch: usize,
    seq: usize,
    offset: usize,
) -> nim_error::Result<Tensor<3>> {
    if batch == 0
        || seq == 0
        || batch.checked_mul(seq) != Some(ids.len())
        || offset
            .checked_add(seq)
            .and_then(|end| end.checked_add(2))
            .is_none_or(|end| end > positions.dims()[0])
        || ids.iter().any(|id| *id as usize >= tokens.dims()[0])
    {
        return Err(nim_error::Diagnostic::message("invalid BART input"));
    }

    let ids = Tensor::<2, Int>::from_data(
        TensorData::new(ids.iter().map(|id| *id as i64).collect(), [batch, seq]),
        device,
    );
    let positions_ids = Tensor::<1, Int>::arange((offset + 2) as i64..(offset + seq + 2) as i64, device)
        .unsqueeze_dim::<2>(0)
        .repeat_dim(0, batch);
    let tokens = module::embedding(as_f32(tokens.value()?), ids) * scale;
    let positions = module::embedding(as_f32(positions.value()?), positions_ids);
    norm.forward(tokens + positions)
}
