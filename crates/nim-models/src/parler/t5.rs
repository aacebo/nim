use burn::tensor::{Device, Int, Tensor, TensorData, activation, module};

use crate::bf16_storage::StoredWeight;
use crate::decoder::{DecoderLinear, DecoderNorm};
use crate::encoder::as_f32;
use crate::weights::Weights;

use super::config::{Activation, T5Config};

pub struct T5Encoder {
    device: Device,
    config: T5Config,
    embeddings: StoredWeight<2>,
    relative: StoredWeight<2>,
    layers: Vec<Layer>,
    norm: DecoderNorm,
}

struct Layer {
    attention_norm: DecoderNorm,
    query: DecoderLinear,
    key: DecoderLinear,
    value: DecoderLinear,
    output: DecoderLinear,
    feed_norm: DecoderNorm,
    first: DecoderLinear,
    gate: Option<DecoderLinear>,
    second: DecoderLinear,
    activation: Activation,
}

impl T5Encoder {
    pub fn new(weights: &Weights, config: &T5Config, device: Device) -> nim_error::Result<Self> {
        if config.num_heads == 0
            || config.d_kv == 0
            || config.relative_attention_num_buckets < 4
            || config.relative_attention_max_distance <= config.relative_attention_num_buckets / 4
        {
            return Err(nim_error::Diagnostic::message("invalid T5 encoder dimensions"));
        }

        let name = if weights.contains("text_encoder.shared.weight") {
            "text_encoder.shared.weight"
        } else {
            "text_encoder.encoder.embed_tokens.weight"
        };

        let mut layers = Vec::with_capacity(config.num_layers);

        for index in 0..config.num_layers {
            layers.push(Layer::new(weights, config, index)?);
        }

        Ok(Self {
            device,
            config: config.clone(),
            embeddings: weights.parameter(name, [config.vocab_size, config.d_model], true)?,
            relative: weights.parameter(
                "text_encoder.encoder.block.0.layer.0.SelfAttention.relative_attention_bias.weight",
                [config.relative_attention_num_buckets, config.num_heads],
                true,
            )?,
            layers,
            norm: DecoderNorm::new(
                weights,
                "text_encoder.encoder.final_layer_norm",
                config.d_model,
                config.layer_norm_epsilon,
                0.0,
            )?,
        })
    }

    pub fn forward(&self, tokens: &[u32]) -> nim_error::Result<Tensor<3>> {
        if tokens.is_empty() || tokens.iter().any(|token| *token as usize >= self.config.vocab_size) {
            return Err(nim_error::Diagnostic::message("invalid T5 encoder input"));
        }

        let seq = tokens.len();
        let ids = Tensor::<2, Int>::from_data(
            TensorData::new(tokens.iter().map(|id| *id as i64).collect(), [1, seq]),
            &self.device,
        );
        let mut hidden = module::embedding(as_f32(self.embeddings.value()?), ids);
        let buckets = self.config.relative_attention_num_buckets;
        let exact = buckets / 4;
        let half = buckets / 2;
        let max_distance = self.config.relative_attention_max_distance;
        let positions = (0..seq)
            .flat_map(|query| {
                (0..seq).map(move |key| {
                    let distance = query.abs_diff(key);
                    let small = if distance < exact {
                        distance
                    } else {
                        let ratio = (distance as f32 / exact as f32).ln() / (max_distance as f32 / exact as f32).ln();
                        (exact + (ratio * (half - exact) as f32) as usize).min(half - 1)
                    };
                    (small + if key > query { half } else { 0 }) as i64
                })
            })
            .collect::<Vec<_>>();
        let ids = Tensor::<2, Int>::from_data(TensorData::new(positions, [seq, seq]), &self.device);
        let bias = module::embedding(as_f32(self.relative.value()?), ids)
            .permute([2, 0, 1])
            .unsqueeze_dim::<4>(0);

        for layer in &self.layers {
            hidden = layer.forward(hidden, &bias, &self.config)?;
        }

        self.norm.forward(hidden)
    }
}

impl Layer {
    fn new(weights: &Weights, config: &T5Config, index: usize) -> nim_error::Result<Self> {
        let block = format!("text_encoder.encoder.block.{index}.layer");
        let attention = format!("{block}.0.SelfAttention");
        let feed = format!("{block}.1.DenseReluDense");
        let inner = config.num_heads * config.d_kv;
        let gated = config.feed_forward_proj.starts_with("gated-");
        let activation = match config.feed_forward_proj.as_str() {
            "relu" => Activation::Relu,
            "gated-gelu" => Activation::NewGelu,
            "gated-silu" => Activation::Silu,
            _ => return Err(nim_error::Diagnostic::message("unsupported T5 feed-forward activation")),
        };

        Ok(Self {
            attention_norm: DecoderNorm::new(
                weights,
                &format!("{block}.0.layer_norm"),
                config.d_model,
                config.layer_norm_epsilon,
                0.0,
            )?,
            query: DecoderLinear::new(weights, &format!("{attention}.q"), config.d_model, inner, false)?,
            key: DecoderLinear::new(weights, &format!("{attention}.k"), config.d_model, inner, false)?,
            value: DecoderLinear::new(weights, &format!("{attention}.v"), config.d_model, inner, false)?,
            output: DecoderLinear::new(weights, &format!("{attention}.o"), inner, config.d_model, false)?,
            feed_norm: DecoderNorm::new(
                weights,
                &format!("{block}.1.layer_norm"),
                config.d_model,
                config.layer_norm_epsilon,
                0.0,
            )?,
            first: DecoderLinear::new(
                weights,
                &format!("{feed}.{}", if gated { "wi_0" } else { "wi" }),
                config.d_model,
                config.d_ff,
                false,
            )?,
            gate: if gated {
                Some(DecoderLinear::new(
                    weights,
                    &format!("{feed}.wi_1"),
                    config.d_model,
                    config.d_ff,
                    false,
                )?)
            } else {
                None
            },
            second: DecoderLinear::new(weights, &format!("{feed}.wo"), config.d_ff, config.d_model, false)?,
            activation,
        })
    }

    fn forward(&self, input: Tensor<3>, bias: &Tensor<4>, config: &T5Config) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, _] = input.dims();
        let normalized = self.attention_norm.forward(input.clone())?;
        let shape = [batch, seq, config.num_heads, config.d_kv];
        let query = self.query.forward(normalized.clone())?.reshape(shape).swap_dims(1, 2);
        let key = self.key.forward(normalized.clone())?.reshape(shape).swap_dims(1, 2);
        let value = self.value.forward(normalized)?.reshape(shape).swap_dims(1, 2);
        let scores = query.matmul(key.swap_dims(2, 3)) + bias.clone();
        let context =
            activation::softmax(scores, 3)
                .matmul(value)
                .swap_dims(1, 2)
                .reshape([batch, seq, config.num_heads * config.d_kv]);
        let hidden = input + self.output.forward(context)?;
        let normalized = self.feed_norm.forward(hidden.clone())?;
        let value = match self.activation {
            Activation::Relu => activation::relu(self.first.forward(normalized.clone())?),
            Activation::Gelu => activation::gelu(self.first.forward(normalized.clone())?),
            Activation::NewGelu | Activation::GeluPytorchTanh => {
                activation::gelu_approximate(self.first.forward(normalized.clone())?)
            }

            Activation::Silu | Activation::Swish => activation::silu(self.first.forward(normalized.clone())?),
        };

        let value = match &self.gate {
            Some(gate) => value * gate.forward(normalized)?,
            None => value,
        };

        Ok(hidden + self.second.forward(value)?)
    }
}
