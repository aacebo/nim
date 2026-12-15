use burn::tensor::{Device, Int, Tensor, TensorData, activation, module};

use crate::bf16_storage::StoredWeight;
use crate::decoder::{DecoderLinear, DecoderNorm, rotary, rotate};
use crate::encoder::as_f32;
use crate::weights::Weights;

use super::config::{Activation, EmbeddingGemmaConfig};

pub struct GemmaModel {
    device: Device,
    config: EmbeddingGemmaConfig,
    embeddings: StoredWeight<2>,
    layers: Vec<GemmaLayer>,
    norm: DecoderNorm,
    dense: Vec<DecoderLinear>,
}

struct GemmaLayer {
    query: DecoderLinear,
    key: DecoderLinear,
    value: DecoderLinear,
    attention: DecoderLinear,
    query_norm: DecoderNorm,
    key_norm: DecoderNorm,
    gate: DecoderLinear,
    up: DecoderLinear,
    down: DecoderLinear,
    input_norm: DecoderNorm,
    post_attention_norm: DecoderNorm,
    pre_feedforward_norm: DecoderNorm,
    post_feedforward_norm: DecoderNorm,
    sliding: bool,
}

impl GemmaModel {
    pub async fn new(
        repo: &dyn nim_ai::Repository,
        weights: Weights,
        device: Device,
        precision: Option<burn::tensor::DType>,
        config: EmbeddingGemmaConfig,
    ) -> nim_error::Result<Self> {
        if config.num_attention_heads == 0
            || config.num_key_value_heads == 0
            || !config.num_attention_heads.is_multiple_of(config.num_key_value_heads)
            || config.head_dim == 0
            || !config.head_dim.is_multiple_of(2)
            || !config.rope_theta.is_finite()
            || config.rope_theta <= 0.0
            || !config.rope_local_base_freq.is_finite()
            || config.rope_local_base_freq <= 0.0
            || config.sliding_window == 0
            || config.sliding_window_pattern == 0
            || config
                .attn_logit_softcapping
                .is_some_and(|value| !value.is_finite() || value <= 0.0)
        {
            return Err(nim_error::Diagnostic::message("invalid EmbeddingGemma configuration"));
        }

        let (config, embeddings, layers, norm) = tokio::task::spawn_blocking(move || {
            let prefix = if weights.contains("model.embed_tokens.weight") {
                "model."
            } else {
                ""
            };

            let embeddings = weights.parameter(
                &format!("{prefix}embed_tokens.weight"),
                [config.vocab_size, config.hidden_size],
                true,
            )?;
            let mut layers = Vec::with_capacity(config.num_hidden_layers);

            for index in 0..config.num_hidden_layers {
                layers.push(GemmaLayer::new(&weights, &config, &format!("{prefix}layers.{index}"), index)?);
            }

            let norm = DecoderNorm::new(
                &weights,
                &format!("{prefix}norm"),
                config.hidden_size,
                config.rms_norm_eps,
                1.0,
            )?;

            Ok::<_, nim_error::Diagnostic>((config, embeddings, layers, norm))
        })
        .await
        .map_err(nim_error::Diagnostic::message)??;

        let mut dense = Vec::new();

        for name in ["2_Dense", "3_Dense"] {
            #[derive(serde::Deserialize)]
            struct DenseConfig {
                in_features: usize,
                out_features: usize,
                bias: bool,
            }

            let dense_config: DenseConfig = crate::files::json(repo, &format!("{name}/config.json")).await?;
            let dense_weights =
                Weights::load_safetensors(repo, &format!("{name}/model.safetensors"), device.clone(), precision).await?;
            let layer = tokio::task::spawn_blocking(move || {
                DecoderLinear::new(
                    &dense_weights,
                    "linear",
                    dense_config.in_features,
                    dense_config.out_features,
                    dense_config.bias,
                )
            })
            .await
            .map_err(nim_error::Diagnostic::message)??;

            dense.push(layer);
        }

        Ok(Self {
            device,
            config,
            embeddings,
            layers,
            norm,
            dense,
        })
    }

    pub fn forward(&self, ids: &[u32]) -> nim_error::Result<Vec<f32>> {
        let seq = ids.len();

        if seq == 0 || seq > self.config.max_position_embeddings || ids.iter().any(|id| *id as usize >= self.config.vocab_size) {
            return Err(nim_error::Diagnostic::message("invalid EmbeddingGemma input"));
        }

        let ids = Tensor::<2, Int>::from_data(
            TensorData::new(ids.iter().map(|id| *id as i64).collect(), [1, seq]),
            &self.device,
        );
        let mut hidden = module::embedding(as_f32(self.embeddings.value()?), ids) * (self.config.hidden_size as f32).sqrt();
        let full = rotary(&self.device, self.config.head_dim, self.config.rope_theta, 0, seq);
        let local = rotary(&self.device, self.config.head_dim, self.config.rope_local_base_freq, 0, seq);
        let mask = (0..seq)
            .flat_map(|i| {
                (0..seq).map(move |j| {
                    if i.abs_diff(j) < self.config.sliding_window {
                        0.0
                    } else {
                        f32::NEG_INFINITY
                    }
                })
            })
            .collect::<Vec<_>>();
        let mask = Tensor::<4>::from_data(TensorData::new(mask, [1, 1, seq, seq]), &self.device);

        for layer in &self.layers {
            let (cos, sin) = if layer.sliding { &local } else { &full };
            hidden = layer.forward(hidden, layer.sliding.then_some(&mask), cos, sin, &self.config)?;
        }

        let mut output = self.norm.forward(hidden)?.mean_dim(1);

        for dense in &self.dense {
            output = dense.forward(output)?;
        }

        output
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)
    }
}

impl GemmaLayer {
    fn new(weights: &Weights, config: &EmbeddingGemmaConfig, name: &str, index: usize) -> nim_error::Result<Self> {
        let hidden = config.hidden_size;
        let query = config.num_attention_heads * config.head_dim;
        let key = config.num_key_value_heads * config.head_dim;
        let attention = format!("{name}.self_attn");
        let mlp = format!("{name}.mlp");
        let norm = |name: &str, size| DecoderNorm::new(weights, name, size, config.rms_norm_eps, 1.0);

        Ok(Self {
            query: DecoderLinear::new(weights, &format!("{attention}.q_proj"), hidden, query, config.attention_bias)?,
            key: DecoderLinear::new(weights, &format!("{attention}.k_proj"), hidden, key, config.attention_bias)?,
            value: DecoderLinear::new(weights, &format!("{attention}.v_proj"), hidden, key, config.attention_bias)?,
            attention: DecoderLinear::new(weights, &format!("{attention}.o_proj"), query, hidden, config.attention_bias)?,
            query_norm: norm(&format!("{attention}.q_norm"), config.head_dim)?,
            key_norm: norm(&format!("{attention}.k_norm"), config.head_dim)?,
            gate: DecoderLinear::new(weights, &format!("{mlp}.gate_proj"), hidden, config.intermediate_size, false)?,
            up: DecoderLinear::new(weights, &format!("{mlp}.up_proj"), hidden, config.intermediate_size, false)?,
            down: DecoderLinear::new(weights, &format!("{mlp}.down_proj"), config.intermediate_size, hidden, false)?,
            input_norm: norm(&format!("{name}.input_layernorm"), hidden)?,
            post_attention_norm: norm(&format!("{name}.post_attention_layernorm"), hidden)?,
            pre_feedforward_norm: norm(&format!("{name}.pre_feedforward_layernorm"), hidden)?,
            post_feedforward_norm: norm(&format!("{name}.post_feedforward_layernorm"), hidden)?,
            sliding: !(index + 1).is_multiple_of(config.sliding_window_pattern),
        })
    }

    fn forward(
        &self,
        input: Tensor<3>,
        mask: Option<&Tensor<4>>,
        cos: &Tensor<4>,
        sin: &Tensor<4>,
        config: &EmbeddingGemmaConfig,
    ) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, _] = input.dims();
        let normalized = self.input_norm.forward(input.clone())?;
        let query = self
            .query
            .forward(normalized.clone())?
            .reshape([batch, seq, config.num_attention_heads, config.head_dim])
            .swap_dims(1, 2);
        let key = self
            .key
            .forward(normalized.clone())?
            .reshape([batch, seq, config.num_key_value_heads, config.head_dim])
            .swap_dims(1, 2);
        let value = self
            .value
            .forward(normalized)?
            .reshape([batch, seq, config.num_key_value_heads, config.head_dim])
            .swap_dims(1, 2);
        let query = rotate(self.query_norm.forward(query)?, cos, sin);
        let key = rotate(self.key_norm.forward(key)?, cos, sin);
        let groups = config.num_attention_heads / config.num_key_value_heads;
        let key =
            key.unsqueeze_dim::<5>(2)
                .repeat_dim(2, groups)
                .reshape([batch, config.num_attention_heads, seq, config.head_dim]);
        let value =
            value
                .unsqueeze_dim::<5>(2)
                .repeat_dim(2, groups)
                .reshape([batch, config.num_attention_heads, seq, config.head_dim]);
        let mut scores = query.matmul(key.swap_dims(2, 3)) / (config.head_dim as f32).sqrt();

        if let Some(cap) = config.attn_logit_softcapping {
            scores = (scores / cap).tanh() * cap;
        }

        if let Some(mask) = mask {
            scores = scores + mask.clone();
        }

        let context = activation::softmax(scores, 3).matmul(value).swap_dims(1, 2).reshape([
            batch,
            seq,
            config.num_attention_heads * config.head_dim,
        ]);
        let hidden = self.post_attention_norm.forward(self.attention.forward(context)?)? + input;
        let normalized = self.pre_feedforward_norm.forward(hidden.clone())?;
        let gate = self.gate.forward(normalized.clone())?;
        let gate = match config.hidden_activation {
            Activation::Gelu => activation::gelu(gate),
            Activation::NewGelu | Activation::GeluPytorchTanh => activation::gelu_approximate(gate),
            Activation::Silu | Activation::Swish => activation::silu(gate),
            Activation::Relu => activation::relu(gate),
        };

        Ok(self
            .post_feedforward_norm
            .forward(self.down.forward(gate * self.up.forward(normalized)?)?)?
            + hidden)
    }
}
