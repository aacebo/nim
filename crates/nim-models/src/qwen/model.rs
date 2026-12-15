use burn::tensor::{Bool, DType, Device, FloatDType, Int, Tensor, TensorData, activation, module};

use crate::bf16_storage::StoredWeight;
use crate::decoder::{DecoderLinear, DecoderNorm, rotate};
use crate::weights::Weights;

use super::config::{Activation, Config};
use super::embedding::Table;
use super::gguf::Reader;
use super::packed::Packed;

#[derive(Clone)]
pub struct QwenConfig {
    vocab: usize,
    hidden: usize,
    intermediate: usize,
    layers: usize,
    heads: usize,
    kv_heads: usize,
    head_dim: usize,
    context: usize,
    rope_theta: f64,
    rope_scaling: bool,
    epsilon: f64,
    qkv_bias: bool,
    output_bias: bool,
    head_norm: bool,
    sliding_window: Option<usize>,
    unsupported_sliding: bool,
    max_window_layers: usize,
    activation: Activation,
    tied_head: Option<bool>,
}

#[derive(Clone)]
pub struct QwenModel {
    device: Device,
    config: QwenConfig,
    embeddings: Embedding,
    layers: Vec<QwenLayer>,
    norm: DecoderNorm,
    head: Option<Projection>,
    rope_frequencies: std::sync::Arc<[f32]>,
}

#[derive(Clone)]
struct QwenLayer {
    query: Projection,
    key: Projection,
    value: Projection,
    attention: Projection,
    query_norm: Option<DecoderNorm>,
    key_norm: Option<DecoderNorm>,
    gate: Projection,
    up: Projection,
    down: Projection,
    input_norm: DecoderNorm,
    post_norm: DecoderNorm,
    cache: Option<KeyValueCache>,
}

#[derive(Clone)]
struct KeyValueCache {
    key: Tensor<4>,
    value: Tensor<4>,
    length: usize,
}

#[derive(Clone)]
enum Embedding {
    Native { table: Table, weight: StoredWeight<2> },
    Packed(Packed),
}

#[derive(Clone)]
enum Projection {
    Native(DecoderLinear),
    Packed { weight: Packed, bias: Option<Tensor<1>> },
}

impl QwenConfig {
    pub fn qwen2(config: &Config) -> Self {
        Self {
            vocab: config.vocab_size,
            hidden: config.hidden_size,
            intermediate: config.intermediate_size,
            layers: config.num_hidden_layers,
            heads: config.num_attention_heads,
            kv_heads: config.num_key_value_heads,
            head_dim: config.hidden_size.checked_div(config.num_attention_heads).unwrap_or(0),
            context: config.max_position_embeddings,
            rope_theta: config.rope_theta,
            rope_scaling: has_scaled_rope(config),
            epsilon: config.rms_norm_eps,
            qkv_bias: true,
            output_bias: false,
            head_norm: false,
            sliding_window: if config.use_sliding_window {
                config.sliding_window
            } else {
                None
            },
            unsupported_sliding: config.use_sliding_window && config.sliding_window.is_none(),
            max_window_layers: config.max_window_layers,
            activation: config.hidden_act,
            tied_head: None,
        }
    }

    pub fn qwen3(config: &Config) -> Self {
        Self {
            vocab: config.vocab_size,
            hidden: config.hidden_size,
            intermediate: config.intermediate_size,
            layers: config.num_hidden_layers,
            heads: config.num_attention_heads,
            kv_heads: config.num_key_value_heads,
            head_dim: config.head_dim,
            context: config.max_position_embeddings,
            rope_theta: config.rope_theta,
            rope_scaling: has_scaled_rope(config),
            epsilon: config.rms_norm_eps,
            qkv_bias: config.attention_bias,
            output_bias: config.attention_bias,
            head_norm: true,
            sliding_window: None,
            unsupported_sliding: config.use_sliding_window,
            max_window_layers: config.num_hidden_layers,
            activation: config.hidden_act,
            tied_head: Some(config.tie_word_embeddings),
        }
    }
}

impl QwenModel {
    pub fn new(weights: &Weights, device: Device, config: QwenConfig) -> nim_error::Result<Self> {
        Self::build(weights, device, config, true)
    }

    pub fn new_embedding(weights: &Weights, device: Device, config: QwenConfig) -> nim_error::Result<Self> {
        Self::build(weights, device, config, false)
    }

    pub fn from_gguf(reader: &mut Reader, device: Device, mut config: QwenConfig) -> nim_error::Result<Self> {
        if config.rope_scaling || config.unsupported_sliding {
            return Err(nim_error::Diagnostic::message(
                "unsupported Qwen rotary scaling or sliding window",
            ));
        }

        if config.heads == 0
            || config.kv_heads == 0
            || !config.heads.is_multiple_of(config.kv_heads)
            || config.head_dim == 0
            || !config.head_dim.is_multiple_of(2)
            || !config.rope_theta.is_finite()
            || config.rope_theta <= 0.0
            || config.sliding_window == Some(0)
        {
            return Err(nim_error::Diagnostic::message("invalid Qwen attention configuration"));
        }

        config.context = reader.context_limit(if config.head_norm { "qwen3" } else { "qwen2" }, config.context)?;

        let shape = [config.vocab, config.hidden];
        let embeddings = Embedding::load(reader, "token_embd.weight", shape, &device)?;
        let mut layers = Vec::with_capacity(config.layers);

        for index in 0..config.layers {
            layers.push(QwenLayer::from_gguf(reader, &config, index, &device)?);
        }

        let norm = gguf_norm(reader, "output_norm.weight", config.hidden, config.epsilon, &device)?;
        let head = if reader.tensors.contains_key("output.weight") {
            Projection::load(reader, "output.weight", shape, None, &device)?
        } else {
            embeddings.projection()?
        };
        let rope_frequencies = (0..config.head_dim / 2)
            .map(|index| config.rope_theta.powf((2 * index) as f64 / config.head_dim as f64) as f32)
            .collect::<Vec<_>>()
            .into();

        Ok(Self {
            device,
            config,
            embeddings,
            layers,
            norm,
            head: Some(head),
            rope_frequencies,
        })
    }

    pub fn clear_kv_cache(&mut self) {
        for layer in &mut self.layers {
            layer.cache = None;
        }
    }

    pub fn prefill_chunk_size(&self) -> usize {
        512
    }

    pub fn forward_native(&mut self, input: Tensor<2, Int>, offset: usize) -> nim_error::Result<Tensor<3>> {
        let result = self
            .hidden(input, offset, &|| false)
            .and_then(|hidden| self.project(hidden, &|| false));

        if result.is_err() {
            self.clear_kv_cache();
        }

        result
    }

    pub fn forward_chunked_native(
        &mut self,
        input: Tensor<2, Int>,
        offset: usize,
        chunk_size: usize,
    ) -> nim_error::Result<Tensor<3>> {
        let result = (|| {
            if chunk_size == 0 {
                return Err(nim_error::Diagnostic::message("Qwen prefill chunk size must be positive"));
            }

            let [batch, length] = input.dims();

            if offset.checked_add(length).is_none() {
                return Err(nim_error::Diagnostic::message("Qwen context length overflow"));
            }

            let mut position = 0;

            while length.saturating_sub(position) > chunk_size {
                self.hidden(
                    input.clone().slice([0..batch, position..position + chunk_size]),
                    offset + position,
                    &|| false,
                )?;
                position += chunk_size;
            }

            self.forward_native(input.slice([0..batch, position..length]), offset + position)
        })();

        if result.is_err() {
            self.clear_kv_cache();
        }

        result
    }

    pub fn forward_hidden_native(&mut self, input: Tensor<2, Int>, offset: usize) -> nim_error::Result<Tensor<3>> {
        let result = self.hidden(input, offset, &|| false);

        if result.is_err() {
            self.clear_kv_cache();
        }

        result
    }

    pub fn forward_tokens(&mut self, input: &[u32], offset: usize, chunk_size: usize) -> nim_error::Result<Tensor<3>> {
        self.forward_tokens_with_cancellation(input, offset, chunk_size, &|| false)
    }

    pub fn forward_tokens_with_cancellation(
        &mut self,
        input: &[u32],
        offset: usize,
        chunk_size: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> nim_error::Result<Tensor<3>> {
        let result = (|| {
            if chunk_size == 0 {
                return Err(nim_error::Diagnostic::message("Qwen prefill chunk size must be positive"));
            }

            self.validate_input(
                1,
                input.len(),
                offset,
                input.iter().any(|id| *id as usize >= self.config.vocab),
            )?;
            let mut position = 0;

            while input.len().saturating_sub(position) > chunk_size {
                if cancelled() {
                    return Err(nim_error::Diagnostic::message("Qwen completion cancelled"));
                }

                self.forward_token_hidden_with_cancellation(
                    &input[position..position + chunk_size],
                    offset + position,
                    cancelled,
                )?;
                position += chunk_size;
            }

            if cancelled() {
                return Err(nim_error::Diagnostic::message("Qwen completion cancelled"));
            }

            let hidden = self.forward_token_hidden_with_cancellation(&input[position..], offset + position, cancelled)?;
            let output = self.project(hidden, cancelled)?;

            if cancelled() {
                return Err(nim_error::Diagnostic::message("Qwen completion cancelled"));
            }

            Ok(output)
        })();

        if result.is_err() {
            self.clear_kv_cache();
        }

        result
    }

    pub fn forward_token_hidden(&mut self, input: &[u32], offset: usize) -> nim_error::Result<Tensor<3>> {
        self.forward_token_hidden_with_cancellation(input, offset, &|| false)
    }

    pub fn forward_batch_hidden(&mut self, input: &[Vec<u32>]) -> nim_error::Result<Tensor<3>> {
        self.forward_batch_hidden_with_cancellation(input, &|| false)
    }

    pub fn forward_batch_hidden_with_cancellation(
        &mut self,
        input: &[Vec<u32>],
        cancelled: &dyn Fn() -> bool,
    ) -> nim_error::Result<Tensor<3>> {
        let result = (|| {
            let batch = input.len();
            let seq = input.iter().map(Vec::len).max().unwrap_or(0);
            let invalid = input
                .iter()
                .any(|row| row.is_empty() || row.iter().any(|id| *id as usize >= self.config.vocab));
            self.validate_input(batch, seq, 0, invalid)?;
            let mut values = Vec::with_capacity(batch * seq);

            for row in input {
                values.extend(row.iter().map(|id| i64::from(*id)));
                values.extend(std::iter::repeat_n(0, seq - row.len()));
            }

            let ids = Tensor::<2, Int>::from_data(TensorData::new(values, [batch, seq]), &self.device);
            self.hidden_validated(ids, 0, cancelled)
        })();

        if result.is_err() {
            self.clear_kv_cache();
        }

        result
    }

    pub fn forward_token_hidden_chunked(&mut self, input: &[u32], chunk_size: usize) -> nim_error::Result<Tensor<3>> {
        self.forward_token_hidden_chunked_with_cancellation(input, chunk_size, &|| false)
    }

    pub fn forward_token_hidden_chunked_with_cancellation(
        &mut self,
        input: &[u32],
        chunk_size: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> nim_error::Result<Tensor<3>> {
        let result = (|| {
            if chunk_size == 0 || input.is_empty() {
                return Err(nim_error::Diagnostic::message("invalid Qwen input or prefill chunk size"));
            }

            let mut hidden = None;

            for (index, chunk) in input.chunks(chunk_size).enumerate() {
                if cancelled() {
                    return Err(nim_error::Diagnostic::message("Qwen embedding cancelled"));
                }

                hidden = Some(self.forward_token_hidden_with_cancellation(chunk, index * chunk_size, cancelled)?);
            }

            if cancelled() {
                return Err(nim_error::Diagnostic::message("Qwen embedding cancelled"));
            }

            hidden.ok_or_else(|| nim_error::Diagnostic::message("Qwen input is empty"))
        })();

        if result.is_err() {
            self.clear_kv_cache();
        }

        result
    }

    fn forward_token_hidden_with_cancellation(
        &mut self,
        input: &[u32],
        offset: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> nim_error::Result<Tensor<3>> {
        let result = (|| {
            self.validate_input(
                1,
                input.len(),
                offset,
                input.iter().any(|id| *id as usize >= self.config.vocab),
            )?;
            let ids = Tensor::<2, Int>::from_data(
                TensorData::new(input.iter().map(|id| i64::from(*id)).collect(), [1, input.len()]),
                &self.device,
            );
            self.hidden_validated(ids, offset, cancelled)
        })();

        if result.is_err() {
            self.clear_kv_cache();
        }

        result
    }

    fn build(weights: &Weights, device: Device, config: QwenConfig, output_head: bool) -> nim_error::Result<Self> {
        if config.rope_scaling {
            return Err(nim_error::Diagnostic::message("Qwen rotary scaling is unsupported"));
        }

        if config.unsupported_sliding {
            return Err(nim_error::Diagnostic::message(
                "unsupported Qwen sliding window configuration",
            ));
        }

        if config.heads == 0
            || config.kv_heads == 0
            || !config.heads.is_multiple_of(config.kv_heads)
            || config.head_dim == 0
            || !config.head_dim.is_multiple_of(2)
            || !config.rope_theta.is_finite()
            || config.rope_theta <= 0.0
            || config.sliding_window == Some(0)
        {
            return Err(nim_error::Diagnostic::message("invalid Qwen attention configuration"));
        }

        let prefix = if weights.contains("model.embed_tokens.weight") {
            "model."
        } else {
            ""
        };

        let embeddings = weights.parameter(&format!("{prefix}embed_tokens.weight"), [config.vocab, config.hidden], true)?;
        let mut layers = Vec::with_capacity(config.layers);

        for index in 0..config.layers {
            layers.push(QwenLayer::new(weights, &config, &format!("{prefix}layers.{index}"))?);
        }

        let norm = DecoderNorm::new(weights, &format!("{prefix}norm"), config.hidden, config.epsilon, 0.0)?;
        let head = if output_head {
            let weight = match config.tied_head {
                Some(true) => embeddings.clone(),
                Some(false) => weights.parameter("lm_head.weight", [config.vocab, config.hidden], true)?,
                None if weights.contains("lm_head.weight") => {
                    weights.parameter("lm_head.weight", [config.vocab, config.hidden], true)?
                }

                None => embeddings.clone(),
            };
            Some(Projection::Native(DecoderLinear::from_weight(weight, None)?))
        } else {
            None
        };

        let rope_frequencies = (0..config.head_dim / 2)
            .map(|index| config.rope_theta.powf((2 * index) as f64 / config.head_dim as f64) as f32)
            .collect::<Vec<_>>()
            .into();

        Ok(Self {
            device,
            config,
            embeddings: Embedding::Native {
                table: Table::new(embeddings.clone())?,
                weight: embeddings,
            },
            layers,
            norm,
            head,
            rope_frequencies,
        })
    }

    fn hidden(&mut self, input: Tensor<2, Int>, offset: usize, cancelled: &dyn Fn() -> bool) -> nim_error::Result<Tensor<3>> {
        let [batch, seq] = input.dims();
        let host_ids = input
            .clone()
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec_as::<i64>()
            .map_err(nim_error::Diagnostic::message)?;

        self.validate_input(
            batch,
            seq,
            offset,
            host_ids.iter().any(|id| *id < 0 || *id as usize >= self.config.vocab),
        )?;
        let result = self.hidden_validated(input.to_device(&self.device), offset, cancelled);

        if result.is_err() {
            self.clear_kv_cache();
        }

        result
    }

    fn validate_input(&self, batch: usize, seq: usize, offset: usize, invalid: bool) -> nim_error::Result<()> {
        if batch == 0 || seq == 0 || offset.checked_add(seq).is_none_or(|end| end > self.config.context) || invalid {
            return Err(nim_error::Diagnostic::message("invalid Qwen input or context length"));
        }

        if self.layers.iter().any(|layer| {
            layer
                .cache
                .as_ref()
                .map_or(offset != 0, |cache| cache.length != offset || cache.key.dims()[0] != batch)
        }) {
            return Err(nim_error::Diagnostic::message("Qwen cache offset does not match the input"));
        }

        Ok(())
    }

    fn project(&self, hidden: Tensor<3>, cancelled: &dyn Fn() -> bool) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, _] = hidden.dims();
        let hidden = hidden.slice([0..batch, seq - 1..seq, 0..self.config.hidden]);
        let head = self
            .head
            .as_ref()
            .ok_or_else(|| nim_error::Diagnostic::message("Qwen model has no language head"))?;

        if cancelled() {
            return Err(nim_error::Diagnostic::message("Qwen execution cancelled"));
        }

        head.forward(hidden)
    }

    fn hidden_validated(
        &mut self,
        ids: Tensor<2, Int>,
        offset: usize,
        cancelled: &dyn Fn() -> bool,
    ) -> nim_error::Result<Tensor<3>> {
        let [_, seq] = ids.dims();
        let mut hidden = self.embeddings.forward(ids)?;
        let (cos, sin) = self.rotary(offset, seq);
        let mut mask = (seq > 1).then(|| Vec::with_capacity(seq * (offset + seq)));
        let mut sliding_mask = self.config.sliding_window.map(|_| Vec::with_capacity(seq * (offset + seq)));

        if mask.is_some() || sliding_mask.is_some() {
            for query in 0..seq {
                for key in 0..offset + seq {
                    let position = offset + query;
                    let causal = key > position;

                    if let Some(mask) = &mut mask {
                        mask.push(causal);
                    }

                    if let (Some(window), Some(sliding)) = (self.config.sliding_window, &mut sliding_mask) {
                        let outside_window = position.saturating_sub(key) >= window;
                        sliding.push(causal || outside_window);
                    }
                }
            }
        }

        let mask =
            mask.map(|values| Tensor::<4, Bool>::from_data(TensorData::new(values, [1, 1, seq, offset + seq]), &self.device));
        let sliding_mask = sliding_mask
            .map(|values| Tensor::<4, Bool>::from_data(TensorData::new(values, [1, 1, seq, offset + seq]), &self.device));

        for (index, layer) in self.layers.iter_mut().enumerate() {
            let mask = if index >= self.config.max_window_layers {
                sliding_mask.as_ref().or(mask.as_ref())
            } else {
                mask.as_ref()
            };
            if cancelled() {
                return Err(nim_error::Diagnostic::message("Qwen execution cancelled"));
            }

            hidden = layer.forward(hidden, mask, &cos, &sin, &self.config)?;
        }

        self.norm.forward(hidden)
    }

    fn rotary(&self, offset: usize, seq: usize) -> (Tensor<4>, Tensor<4>) {
        let half = self.rope_frequencies.len();
        let mut cos = Vec::with_capacity(seq * half);
        let mut sin = Vec::with_capacity(seq * half);

        for position in offset..offset + seq {
            for frequency in self.rope_frequencies.iter() {
                let angle = position as f32 / frequency;
                cos.push(angle.cos());
                sin.push(angle.sin());
            }
        }

        (
            Tensor::from_data(TensorData::new(cos, [1, 1, seq, half]), &self.device),
            Tensor::from_data(TensorData::new(sin, [1, 1, seq, half]), &self.device),
        )
    }
}

impl Embedding {
    fn load(reader: &mut Reader, name: &str, shape: [usize; 2], device: &Device) -> nim_error::Result<Self> {
        let entry = reader
            .tensors
            .get(name)
            .ok_or_else(|| nim_error::Diagnostic::message(format!("GGUF tensor `{name}` is missing")))?;

        if entry.shape != shape {
            return Err(nim_error::Diagnostic::message(format!(
                "GGUF tensor `{name}` has an invalid shape"
            )));
        }

        let dtype = entry.dtype;

        if matches!(dtype, 0 | 1 | 30) {
            let weight = gguf_weight(reader, name, shape, device)?;
            return Ok(Self::Native {
                table: Table::new(weight.clone())?,
                weight,
            });
        }

        Ok(Self::Packed(Packed::new(&reader.read(name)?, dtype, shape, device)?))
    }

    fn forward(&self, ids: Tensor<2, Int>) -> nim_error::Result<Tensor<3>> {
        match self {
            Self::Native { table, .. } => table.forward(ids),
            Self::Packed(weight) => weight.embedding(ids),
        }
    }

    fn projection(&self) -> nim_error::Result<Projection> {
        match self {
            Self::Native { weight, .. } => Ok(Projection::Native(DecoderLinear::from_weight(weight.clone(), None)?)),
            Self::Packed(weight) => Ok(Projection::Packed {
                weight: weight.clone(),
                bias: None,
            }),
        }
    }
}

impl Projection {
    fn load(
        reader: &mut Reader,
        name: &str,
        shape: [usize; 2],
        bias: Option<Tensor<1>>,
        device: &Device,
    ) -> nim_error::Result<Self> {
        let entry = reader
            .tensors
            .get(name)
            .ok_or_else(|| nim_error::Diagnostic::message(format!("GGUF tensor `{name}` is missing")))?;

        if entry.shape != shape {
            return Err(nim_error::Diagnostic::message(format!(
                "GGUF tensor `{name}` has an invalid shape"
            )));
        }

        let dtype = entry.dtype;

        if matches!(dtype, 0 | 1 | 30) {
            let weight = gguf_weight(reader, name, shape, device)?;
            return Ok(Self::Native(DecoderLinear::from_weight(
                weight,
                bias.map(StoredWeight::Native),
            )?));
        }

        Ok(Self::Packed {
            weight: Packed::new(&reader.read(name)?, dtype, shape, device)?,
            bias,
        })
    }

    fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        match self {
            Self::Native(layer) => layer.forward(input),
            Self::Packed { weight, bias } => {
                let output = weight.linear(input)?;
                Ok(match bias {
                    Some(bias) => output + bias.clone().cast(FloatDType::F32).unsqueeze::<3>(),
                    None => output,
                })
            }
        }
    }
}

fn gguf_tensor<const D: usize>(
    reader: &mut Reader,
    name: &str,
    shape: [usize; D],
    device: &Device,
) -> nim_error::Result<Tensor<D>> {
    gguf_weight(reader, name, shape, device)?.value()
}

fn gguf_weight<const D: usize>(
    reader: &mut Reader,
    name: &str,
    shape: [usize; D],
    device: &Device,
) -> nim_error::Result<StoredWeight<D>> {
    let entry = reader
        .tensors
        .get(name)
        .ok_or_else(|| nim_error::Diagnostic::message(format!("GGUF tensor `{name}` is missing")))?;

    if entry.shape != shape {
        return Err(nim_error::Diagnostic::message(format!(
            "GGUF tensor `{name}` has an invalid shape"
        )));
    }

    let dtype = match entry.dtype {
        0 => DType::F32,
        1 => DType::F16,
        30 => DType::BF16,
        other => {
            return Err(nim_error::Diagnostic::message(format!(
                "GGUF tensor `{name}` has unsupported type {other}"
            )));
        }
    };

    if dtype == DType::BF16 && !device.supports_dtype(dtype) {
        let bytes = reader.read(name)?;
        let words = bytes
            .chunks(4)
            .map(|chunk| {
                let mut bytes = [0; 4];
                bytes[..chunk.len()].copy_from_slice(chunk);
                i32::from_le_bytes(bytes)
            })
            .collect::<Vec<_>>();
        let count = words.len();
        let data = Tensor::<1, Int>::from_data(TensorData::new(words, [count]), (device, DType::I32));
        tracing::info!(target: "nim_ai::models", tensor = name, "retaining GGUF BF16 weights in packed storage for per-operation conversion");
        return Ok(StoredWeight::Packed { data, shape });
    }

    if !device.supports_dtype(dtype) {
        return Err(nim_error::Diagnostic::message(format!(
            "device does not support GGUF tensor `{name}` with {dtype:?}"
        )));
    }

    let data = TensorData::try_from_bytes_vec(reader.read(name)?, shape, dtype).map_err(nim_error::Diagnostic::message)?;
    Ok(StoredWeight::Native(Tensor::from_data(data, (device, dtype))))
}

fn gguf_norm(reader: &mut Reader, name: &str, size: usize, epsilon: f64, device: &Device) -> nim_error::Result<DecoderNorm> {
    Ok(DecoderNorm::from_weight(
        gguf_weight(reader, name, [size], device)?,
        epsilon,
        0.0,
    ))
}

impl QwenLayer {
    fn new(weights: &Weights, config: &QwenConfig, name: &str) -> nim_error::Result<Self> {
        let hidden = config.hidden;
        let query = config.heads * config.head_dim;
        let key = config.kv_heads * config.head_dim;
        let attention = format!("{name}.self_attn");
        let mlp = format!("{name}.mlp");

        Ok(Self {
            query: Projection::Native(DecoderLinear::new(
                weights,
                &format!("{attention}.q_proj"),
                hidden,
                query,
                config.qkv_bias,
            )?),
            key: Projection::Native(DecoderLinear::new(
                weights,
                &format!("{attention}.k_proj"),
                hidden,
                key,
                config.qkv_bias,
            )?),
            value: Projection::Native(DecoderLinear::new(
                weights,
                &format!("{attention}.v_proj"),
                hidden,
                key,
                config.qkv_bias,
            )?),
            attention: Projection::Native(DecoderLinear::new(
                weights,
                &format!("{attention}.o_proj"),
                query,
                hidden,
                config.output_bias,
            )?),
            query_norm: config
                .head_norm
                .then(|| DecoderNorm::new(weights, &format!("{attention}.q_norm"), config.head_dim, config.epsilon, 0.0))
                .transpose()?,
            key_norm: config
                .head_norm
                .then(|| DecoderNorm::new(weights, &format!("{attention}.k_norm"), config.head_dim, config.epsilon, 0.0))
                .transpose()?,
            gate: Projection::Native(DecoderLinear::new(
                weights,
                &format!("{mlp}.gate_proj"),
                hidden,
                config.intermediate,
                false,
            )?),
            up: Projection::Native(DecoderLinear::new(
                weights,
                &format!("{mlp}.up_proj"),
                hidden,
                config.intermediate,
                false,
            )?),
            down: Projection::Native(DecoderLinear::new(
                weights,
                &format!("{mlp}.down_proj"),
                config.intermediate,
                hidden,
                false,
            )?),
            input_norm: DecoderNorm::new(weights, &format!("{name}.input_layernorm"), hidden, config.epsilon, 0.0)?,
            post_norm: DecoderNorm::new(
                weights,
                &format!("{name}.post_attention_layernorm"),
                hidden,
                config.epsilon,
                0.0,
            )?,
            cache: None,
        })
    }

    fn from_gguf(reader: &mut Reader, config: &QwenConfig, index: usize, device: &Device) -> nim_error::Result<Self> {
        let prefix = format!("blk.{index}");
        let hidden = config.hidden;
        let query = config.heads * config.head_dim;
        let key = config.kv_heads * config.head_dim;
        let bias = |reader: &mut Reader, name: &str, size| {
            config
                .qkv_bias
                .then(|| gguf_tensor(reader, &format!("{prefix}.{name}.bias"), [size], device))
                .transpose()
        };
        let query_bias = bias(reader, "attn_q", query)?;
        let key_bias = bias(reader, "attn_k", key)?;
        let value_bias = bias(reader, "attn_v", key)?;
        let output_bias = if config.output_bias {
            Some(gguf_tensor(reader, &format!("{prefix}.attn_output.bias"), [hidden], device)?)
        } else {
            None
        };

        Ok(Self {
            query: Projection::load(
                reader,
                &format!("{prefix}.attn_q.weight"),
                [query, hidden],
                query_bias,
                device,
            )?,
            key: Projection::load(reader, &format!("{prefix}.attn_k.weight"), [key, hidden], key_bias, device)?,
            value: Projection::load(reader, &format!("{prefix}.attn_v.weight"), [key, hidden], value_bias, device)?,
            attention: Projection::load(
                reader,
                &format!("{prefix}.attn_output.weight"),
                [hidden, query],
                output_bias,
                device,
            )?,
            query_norm: config
                .head_norm
                .then(|| {
                    gguf_norm(
                        reader,
                        &format!("{prefix}.attn_q_norm.weight"),
                        config.head_dim,
                        config.epsilon,
                        device,
                    )
                })
                .transpose()?,
            key_norm: config
                .head_norm
                .then(|| {
                    gguf_norm(
                        reader,
                        &format!("{prefix}.attn_k_norm.weight"),
                        config.head_dim,
                        config.epsilon,
                        device,
                    )
                })
                .transpose()?,
            gate: Projection::load(
                reader,
                &format!("{prefix}.ffn_gate.weight"),
                [config.intermediate, hidden],
                None,
                device,
            )?,
            up: Projection::load(
                reader,
                &format!("{prefix}.ffn_up.weight"),
                [config.intermediate, hidden],
                None,
                device,
            )?,
            down: Projection::load(
                reader,
                &format!("{prefix}.ffn_down.weight"),
                [hidden, config.intermediate],
                None,
                device,
            )?,
            input_norm: gguf_norm(reader, &format!("{prefix}.attn_norm.weight"), hidden, config.epsilon, device)?,
            post_norm: gguf_norm(reader, &format!("{prefix}.ffn_norm.weight"), hidden, config.epsilon, device)?,
            cache: None,
        })
    }

    fn forward(
        &mut self,
        input: Tensor<3>,
        mask: Option<&Tensor<4, Bool>>,
        cos: &Tensor<4>,
        sin: &Tensor<4>,
        config: &QwenConfig,
    ) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, _] = input.dims();
        let normalized = self.input_norm.forward(input.clone())?;
        let query = self
            .query
            .forward(normalized.clone())?
            .reshape([batch, seq, config.heads, config.head_dim])
            .swap_dims(1, 2);
        let key = self
            .key
            .forward(normalized.clone())?
            .reshape([batch, seq, config.kv_heads, config.head_dim])
            .swap_dims(1, 2);
        let value = self
            .value
            .forward(normalized)?
            .reshape([batch, seq, config.kv_heads, config.head_dim])
            .swap_dims(1, 2);
        let query = match &self.query_norm {
            Some(norm) => norm.forward(query)?,
            None => query,
        };

        let key = match &self.key_norm {
            Some(norm) => norm.forward(key)?,
            None => key,
        };

        let query = rotate(query, cos, sin);
        let key = rotate(key, cos, sin);
        let previous = self.cache.take();
        let offset = previous.as_ref().map_or(0, |cache| cache.length);
        let length = offset + seq;
        let (cached_key, cached_value) = match previous {
            Some(cache) if cache.key.dims()[2] >= length => (cache.key, cache.value),
            previous => {
                let capacity = length
                    .checked_next_power_of_two()
                    .unwrap_or(config.context)
                    .min(config.context);
                let shape = [batch, config.kv_heads, capacity, config.head_dim];
                let device = key.device();
                let mut cached_key = Tensor::<4>::zeros(shape, &device);
                let mut cached_value = Tensor::<4>::zeros(shape, &device);

                if let Some(cache) = previous {
                    let range = [0..batch, 0..config.kv_heads, 0..offset, 0..config.head_dim];
                    cached_key = cached_key.slice_assign(range.clone(), cache.key.slice(range.clone()));
                    cached_value = cached_value.slice_assign(range.clone(), cache.value.slice(range));
                }

                (cached_key, cached_value)
            }
        };
        let range = [0..batch, 0..config.kv_heads, offset..length, 0..config.head_dim];
        let cached_key = cached_key.slice_assign(range.clone(), key);
        let cached_value = cached_value.slice_assign(range, value);
        let range = [0..batch, 0..config.kv_heads, 0..length, 0..config.head_dim];
        let key = cached_key.clone().slice(range.clone());
        let value = cached_value.clone().slice(range);
        self.cache = Some(KeyValueCache {
            key: cached_key,
            value: cached_value,
            length,
        });
        let groups = config.heads / config.kv_heads;
        let key = key
            .unsqueeze_dim::<5>(2)
            .repeat_dim(2, groups)
            .reshape([batch, config.heads, length, config.head_dim]);
        let value = value
            .unsqueeze_dim::<5>(2)
            .repeat_dim(2, groups)
            .reshape([batch, config.heads, length, config.head_dim]);
        let context = module::attention(query, key, value, mask.cloned(), None, Default::default())
            .swap_dims(1, 2)
            .reshape([batch, seq, config.heads * config.head_dim]);
        let hidden = self.attention.forward(context)? + input;
        let normalized = self.post_norm.forward(hidden.clone())?;
        let gate = self.gate.forward(normalized.clone())?;
        let gate = match config.activation {
            Activation::Silu | Activation::Swish => activation::silu(gate),
            Activation::Gelu => activation::gelu(gate),
            Activation::NewGelu | Activation::GeluPytorchTanh => activation::gelu_approximate(gate),
            Activation::Relu => activation::relu(gate),
            Activation::Relu2 => activation::relu(gate).square(),
            Activation::Relu6 => activation::relu6(gate),
            Activation::Sigmoid => activation::sigmoid(gate),
        };

        let feedforward = gate * self.up.forward(normalized)?;
        Ok(self.down.forward(feedforward)? + hidden)
    }
}

fn has_scaled_rope(config: &Config) -> bool {
    match &config.rope_scaling {
        None => false,
        Some(serde_json::Value::Object(values)) if !values.is_empty() => !values
            .iter()
            .all(|(key, value)| matches!(key.as_str(), "type" | "rope_type") && value.as_str() == Some("default")),
        Some(_) => true,
    }
}
