use burn::tensor::{Device, Int, Tensor, TensorData, activation, module};
use rand::{
    SeedableRng,
    distr::{Distribution, weighted::WeightedIndex},
    rngs::StdRng,
};

use crate::bf16_storage::StoredWeight;
use crate::decoder::DecoderLinear;
use crate::encoder::{EncoderNorm, as_f32, linear};
use crate::weights::Weights;

use super::config::{Activation, DecoderConfig, ParlerConfig};
use super::dac::Dac;
use super::t5::T5Encoder;

pub struct ParlerModel {
    device: Device,
    config: ParlerConfig,
    text: T5Encoder,
    projection: Option<DecoderLinear>,
    prompts: StoredWeight<2>,
    embeddings: Vec<StoredWeight<2>>,
    positions: StoredWeight<2>,
    layers: Vec<Layer>,
    norm: EncoderNorm,
    heads: StoredWeight<2>,
    dac: Dac,
}

struct Layer {
    norm: EncoderNorm,
    attention: Attention,
    cross_norm: EncoderNorm,
    cross: Attention,
    final_norm: EncoderNorm,
    first: DecoderLinear,
    second: DecoderLinear,
    activation: Activation,
}

struct Attention {
    query: DecoderLinear,
    key: DecoderLinear,
    value: DecoderLinear,
    output: DecoderLinear,
    heads: usize,
    kv_heads: usize,
    cache: Option<(Tensor<4>, Tensor<4>)>,
}

impl ParlerModel {
    pub fn new(weights: &Weights, config: &ParlerConfig, device: Device) -> nim_error::Result<Self> {
        let decoder = &config.model.decoder;
        let kv = decoder.num_key_value_heads.unwrap_or(decoder.num_attention_heads);
        let cross_kv = decoder.num_cross_attention_key_value_heads.unwrap_or(kv);

        if decoder.rope_embeddings
            || decoder.num_attention_heads == 0
            || kv == 0
            || cross_kv == 0
            || !decoder.hidden_size.is_multiple_of(decoder.num_attention_heads)
            || !decoder.num_attention_heads.is_multiple_of(kv)
            || !decoder.num_attention_heads.is_multiple_of(cross_kv)
            || decoder.num_codebooks == 0
        {
            return Err(nim_error::Diagnostic::message("unsupported Parler decoder configuration"));
        }

        let mut embeddings = Vec::with_capacity(decoder.num_codebooks);

        for index in 0..decoder.num_codebooks {
            embeddings.push(weights.parameter(
                &format!("decoder.model.decoder.embed_tokens.{index}.weight"),
                [decoder.vocab_size + 1, decoder.hidden_size],
                true,
            )?);
        }

        let mut layers = Vec::with_capacity(decoder.num_hidden_layers);

        for index in 0..decoder.num_hidden_layers {
            layers.push(Layer::new(
                weights,
                &format!("decoder.model.decoder.layers.{index}"),
                decoder,
            )?);
        }

        let projection = if config.model.text_encoder.d_model != decoder.hidden_size {
            Some(DecoderLinear::new(
                weights,
                "enc_to_dec_proj",
                config.model.text_encoder.d_model,
                decoder.hidden_size,
                true,
            )?)
        } else {
            None
        };

        Ok(Self {
            text: T5Encoder::new(weights, &config.model.text_encoder, device.clone())?,
            projection,
            prompts: weights.parameter("embed_prompts.weight", [config.model.vocab_size, decoder.hidden_size], true)?,
            positions: weights.parameter(
                "decoder.model.decoder.embed_positions.weights",
                [decoder.max_position_embeddings, decoder.hidden_size],
                true,
            )?,
            embeddings,
            layers,
            norm: EncoderNorm::new(weights, "decoder.model.decoder.layer_norm", decoder.hidden_size, 1e-5)?,
            heads: weights.parameter(
                "decoder.lm_heads.weight",
                [decoder.num_codebooks * decoder.vocab_size, decoder.hidden_size],
                true,
            )?,
            dac: Dac::new(weights, &config.model.audio_encoder, device.clone())?,
            device,
            config: config.clone(),
        })
    }

    pub fn generate(&mut self, prompt: &[u32], description: &[u32]) -> nim_error::Result<Vec<f32>> {
        for layer in &mut self.layers {
            layer.attention.cache = None;
        }

        let result = self.generate_audio(prompt, description);

        for layer in &mut self.layers {
            layer.attention.cache = None;
        }

        result
    }

    fn generate_audio(&mut self, prompt: &[u32], description: &[u32]) -> nim_error::Result<Vec<f32>> {
        let config = &self.config.model.decoder;
        let prompt_len = prompt.len();
        let limit = config
            .max_position_embeddings
            .checked_sub(prompt_len)
            .filter(|limit| *limit > config.num_codebooks)
            .ok_or_else(|| nim_error::Diagnostic::message("Parler text exceeds the available context"))?;

        if prompt.is_empty() || prompt.iter().any(|id| *id as usize >= self.prompts.dims()[0]) {
            return Err(nim_error::Diagnostic::message("invalid Parler prompt"));
        }

        let encoded = self.text.forward(description)?;
        let encoded = match &self.projection {
            Some(projection) => projection.forward(encoded)?,
            None => encoded,
        };

        let prompt_ids = Tensor::<2, Int>::from_data(
            TensorData::new(prompt.iter().map(|id| *id as i64).collect(), [1, prompt_len]),
            &self.device,
        );
        let prompt_hidden = module::embedding(as_f32(self.prompts.value()?), prompt_ids);
        let mut tokens = vec![self.config.model.decoder_start_token_id; config.num_codebooks];
        let mut output = vec![Vec::new(); config.num_codebooks];
        let mut rng = StdRng::seed_from_u64(0);
        let mut complete = false;

        for step in 0..limit {
            let mut hidden = Tensor::<3>::zeros([1, 1, config.hidden_size], &self.device);

            for (embedding, token) in self.embeddings.iter().zip(&tokens) {
                if *token as usize >= embedding.dims()[0] {
                    return Err(nim_error::Diagnostic::message("Parler code is out of range"));
                }

                let id = Tensor::<2, Int>::from_data(TensorData::new(vec![*token as i64], [1, 1]), &self.device);
                hidden = hidden + module::embedding(as_f32(embedding.value()?), id);
            }

            let position = if step == 0 { 0 } else { step + prompt_len };

            if step == 0 {
                hidden = Tensor::cat(vec![prompt_hidden.clone(), hidden], 1);
            }

            let seq = hidden.dims()[1];
            let pos = as_f32(self.positions.value()?)
                .slice([position..position + seq, 0..config.hidden_size])
                .unsqueeze_dim::<3>(0);
            hidden = hidden + pos;
            let keys = position + seq;
            let mask = (0..seq)
                .flat_map(|i| (0..keys).map(move |j| if i + keys < j + seq { f32::NEG_INFINITY } else { 0.0 }))
                .collect::<Vec<_>>();
            let mask = Tensor::<4>::from_data(TensorData::new(mask, [1, 1, seq, keys]), &self.device);

            for layer in &mut self.layers {
                hidden = layer.forward(hidden, &mask, &encoded)?;
            }

            hidden = self.norm.forward(hidden)?.slice([0..1, seq - 1..seq, 0..config.hidden_size]);
            let logits = linear(hidden, self.heads.value()?, None);
            let logits = logits
                .try_into_data()
                .map_err(nim_error::Diagnostic::message)?
                .try_to_vec::<f32>()
                .map_err(nim_error::Diagnostic::message)?;

            for (index, token) in tokens.iter_mut().enumerate().take((step + 1).min(config.num_codebooks)) {
                if *token != self.config.model.pad_token_id {
                    *token = sample(&logits[index * config.vocab_size..(index + 1) * config.vocab_size], &mut rng)?;
                }
            }

            if tokens.iter().all(|token| *token == self.config.model.pad_token_id) {
                complete = true;
                break;
            }

            for (index, token) in tokens.iter().copied().enumerate() {
                if token != self.config.model.decoder_start_token_id && token != self.config.model.pad_token_id {
                    output[index].push(token);
                }
            }
        }

        if !complete {
            return Err(nim_error::Diagnostic::message("Parler reached its generation limit"));
        }

        let length = output.iter().map(Vec::len).min().unwrap_or(0);

        if length == 0 {
            return Err(nim_error::Diagnostic::message("Parler produced no audio"));
        }

        for tokens in &mut output {
            tokens.truncate(length);
        }

        self.dac.decode(&output)
    }
}

impl Layer {
    fn new(weights: &Weights, name: &str, config: &DecoderConfig) -> nim_error::Result<Self> {
        let activation = config.activation_function;
        let kv = config.num_key_value_heads.unwrap_or(config.num_attention_heads);
        let cross_kv = config.num_cross_attention_key_value_heads.unwrap_or(kv);
        Ok(Self {
            norm: EncoderNorm::new(weights, &format!("{name}.self_attn_layer_norm"), config.hidden_size, 1e-5)?,
            attention: Attention::new(weights, &format!("{name}.self_attn"), config, kv)?,
            cross_norm: EncoderNorm::new(weights, &format!("{name}.encoder_attn_layer_norm"), config.hidden_size, 1e-5)?,
            cross: Attention::new(weights, &format!("{name}.encoder_attn"), config, cross_kv)?,
            final_norm: EncoderNorm::new(weights, &format!("{name}.final_layer_norm"), config.hidden_size, 1e-5)?,
            first: DecoderLinear::new(weights, &format!("{name}.fc1"), config.hidden_size, config.ffn_dim, false)?,
            second: DecoderLinear::new(weights, &format!("{name}.fc2"), config.ffn_dim, config.hidden_size, false)?,
            activation,
        })
    }

    fn forward(&mut self, input: Tensor<3>, mask: &Tensor<4>, encoded: &Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let hidden = self.attention.forward(self.norm.forward(input.clone())?, None, Some(mask))? + input;
        let output = self
            .cross
            .forward(self.cross_norm.forward(hidden.clone())?, Some(encoded), None)?
            + hidden;
        let input = self.first.forward(self.final_norm.forward(output.clone())?)?;
        let input = match self.activation {
            Activation::Relu => activation::relu(input),
            Activation::Gelu => activation::gelu(input),
            Activation::NewGelu | Activation::GeluPytorchTanh => activation::gelu_approximate(input),
            Activation::Silu | Activation::Swish => activation::silu(input),
        };

        Ok(output + self.second.forward(input)?)
    }
}

impl Attention {
    fn new(weights: &Weights, name: &str, config: &DecoderConfig, kv_heads: usize) -> nim_error::Result<Self> {
        let hidden = config.hidden_size;
        let kv_size = kv_heads * hidden / config.num_attention_heads;
        Ok(Self {
            query: DecoderLinear::new(weights, &format!("{name}.q_proj"), hidden, hidden, false)?,
            key: DecoderLinear::new(weights, &format!("{name}.k_proj"), hidden, kv_size, false)?,
            value: DecoderLinear::new(weights, &format!("{name}.v_proj"), hidden, kv_size, false)?,
            output: DecoderLinear::new(weights, &format!("{name}.out_proj"), hidden, hidden, false)?,
            heads: config.num_attention_heads,
            kv_heads,
            cache: None,
        })
    }

    fn forward(
        &mut self,
        input: Tensor<3>,
        encoded: Option<&Tensor<3>>,
        mask: Option<&Tensor<4>>,
    ) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, hidden] = input.dims();
        let size = hidden / self.heads;
        let context = encoded.cloned().unwrap_or_else(|| input.clone());
        let length = context.dims()[1];
        let query = self
            .query
            .forward(input)?
            .reshape([batch, seq, self.heads, size])
            .swap_dims(1, 2);
        let mut key = self
            .key
            .forward(context.clone())?
            .reshape([batch, length, self.kv_heads, size])
            .swap_dims(1, 2);
        let mut value = self
            .value
            .forward(context)?
            .reshape([batch, length, self.kv_heads, size])
            .swap_dims(1, 2);

        if encoded.is_none() {
            if let Some((previous_key, previous_value)) = self.cache.take() {
                key = Tensor::cat(vec![previous_key, key], 2);
                value = Tensor::cat(vec![previous_value, value], 2);
            }

            self.cache = Some((key.clone(), value.clone()));
        }

        let groups = self.heads / self.kv_heads;

        if groups > 1 {
            let length = key.dims()[2];
            key = key
                .unsqueeze_dim::<5>(2)
                .repeat_dim(2, groups)
                .reshape([batch, self.heads, length, size]);
            value = value
                .unsqueeze_dim::<5>(2)
                .repeat_dim(2, groups)
                .reshape([batch, self.heads, length, size]);
        }

        let mut scores = query.matmul(key.swap_dims(2, 3)) / (size as f32).sqrt();

        if let Some(mask) = mask {
            scores = scores + mask.clone();
        }

        self.output.forward(
            activation::softmax(scores, 3)
                .matmul(value)
                .swap_dims(1, 2)
                .reshape([batch, seq, hidden]),
        )
    }
}

fn sample(logits: &[f32], rng: &mut StdRng) -> nim_error::Result<u32> {
    let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let probabilities = logits.iter().map(|value| (*value - max).exp()).collect::<Vec<_>>();
    let mut indices = (0..probabilities.len()).collect::<Vec<_>>();
    let count = 50.min(indices.len());

    if count < indices.len() {
        indices.select_nth_unstable_by(count, |left, right| probabilities[*right].total_cmp(&probabilities[*left]));
    }

    indices.truncate(count);
    let weights = indices.iter().map(|index| probabilities[*index]).collect::<Vec<_>>();
    let distribution = WeightedIndex::new(weights).map_err(nim_error::Diagnostic::message)?;
    Ok(indices[distribution.sample(rng)] as u32)
}
