use burn::tensor::{Device, Int, Tensor, TensorData, activation, module, ops::ConvOptions};

use crate::bf16_storage::StoredWeight;
use crate::decoder::DecoderLinear;
use crate::encoder::{EncoderNorm, as_f32, checked_operation, convolution_weight, linear};
use crate::weights::Weights;

use super::WhisperConfig;
use super::config::WhisperModelConfig;

pub struct WhisperModel {
    whisper: WhisperNetwork,
}

struct WhisperNetwork {
    device: Device,
    config: WhisperModelConfig,
    first: Conv,
    second: Conv,
    encoder: Vec<Block>,
    encoder_norm: EncoderNorm,
    words: StoredWeight<2>,
    positions: StoredWeight<2>,
    decoder: Vec<Block>,
    decoder_norm: EncoderNorm,
}

struct Conv {
    weight: StoredWeight<2>,
    bias: StoredWeight<1>,
    shape: [usize; 3],
    repeats: usize,
    stride: usize,
}

struct Block {
    attention_norm: EncoderNorm,
    attention: Attention,
    cross: Option<(EncoderNorm, Attention)>,
    final_norm: EncoderNorm,
    first: DecoderLinear,
    second: DecoderLinear,
}

struct Attention {
    query: DecoderLinear,
    key: DecoderLinear,
    value: DecoderLinear,
    output: DecoderLinear,
    heads: usize,
}

impl WhisperModel {
    pub fn new(config: &WhisperConfig, weights: &crate::weights::Weights, device: Device) -> nim_error::Result<Self> {
        Ok(Self {
            whisper: WhisperNetwork::new(weights, config.model(), device)?,
        })
    }

    pub fn encode(&mut self, input: &Tensor<3>) -> nim_error::Result<Tensor<3>> {
        self.whisper.encode(input)
    }

    pub fn logits(&mut self, audio: &Tensor<3>, tokens: &[u32]) -> nim_error::Result<Tensor<2>> {
        self.whisper.logits(audio, tokens)
    }
}

impl WhisperNetwork {
    fn new(weights: &Weights, config: &WhisperModelConfig, device: Device) -> nim_error::Result<Self> {
        if config.d_model == 0
            || config.encoder_attention_heads == 0
            || config.decoder_attention_heads == 0
            || !config.d_model.is_multiple_of(config.encoder_attention_heads)
            || !config.d_model.is_multiple_of(config.decoder_attention_heads)
        {
            return Err(nim_error::Diagnostic::message("invalid Whisper attention configuration"));
        }

        let mut encoder = Vec::new();
        let mut decoder = Vec::new();

        for index in 0..config.encoder_layers {
            encoder.push(Block::new(
                weights,
                &format!("model.encoder.layers.{index}"),
                config.d_model,
                config.encoder_attention_heads,
                false,
            )?);
        }

        for index in 0..config.decoder_layers {
            decoder.push(Block::new(
                weights,
                &format!("model.decoder.layers.{index}"),
                config.d_model,
                config.decoder_attention_heads,
                true,
            )?);
        }

        Ok(Self {
            device,
            config: config.clone(),
            first: Conv::new(weights, "model.encoder.conv1", config.num_mel_bins, config.d_model, 1)?,
            second: Conv::new(weights, "model.encoder.conv2", config.d_model, config.d_model, 2)?,
            encoder,
            encoder_norm: EncoderNorm::new(weights, "model.encoder.layer_norm", config.d_model, 1e-5)?,
            words: weights.parameter("model.decoder.embed_tokens.weight", [config.vocab_size, config.d_model], true)?,
            positions: weights.parameter(
                "model.decoder.embed_positions.weight",
                [config.max_target_positions, config.d_model],
                true,
            )?,
            decoder,
            decoder_norm: EncoderNorm::new(weights, "model.decoder.layer_norm", config.d_model, 1e-5)?,
        })
    }

    fn encode(&self, input: &Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let [_, bins, _] = input.dims();

        if bins != self.config.num_mel_bins {
            return Err(nim_error::Diagnostic::message("incorrect Whisper mel dimension"));
        }

        let output = input.clone().to_device(&self.device);
        let output = activation::gelu_approximate(self.first.forward(output)?);
        let mut output = activation::gelu_approximate(self.second.forward(output)?).swap_dims(1, 2);
        let [_, seq, hidden] = output.dims();

        if seq > self.config.max_source_positions || hidden < 4 || hidden % 2 != 0 {
            return Err(nim_error::Diagnostic::message("invalid Whisper audio length or hidden size"));
        }

        let half = hidden / 2;
        let increment = 10000f32.ln() / (half - 1) as f32;
        let mut positions = Vec::with_capacity(seq * hidden);

        for position in 0..seq {
            for function in [f32::sin, f32::cos] {
                for index in 0..half {
                    positions.push(function(position as f32 * (-(index as f32) * increment).exp()));
                }
            }
        }

        output = output + Tensor::<3>::from_data(TensorData::new(positions, [1, seq, hidden]), &self.device);

        for block in &self.encoder {
            output = block.forward(output, None, None)?;
        }

        self.encoder_norm.forward(output)
    }

    fn logits(&self, audio: &Tensor<3>, tokens: &[u32]) -> nim_error::Result<Tensor<2>> {
        if tokens.is_empty()
            || tokens.len() > self.config.max_target_positions
            || tokens.iter().any(|token| *token as usize >= self.config.vocab_size)
        {
            return Err(nim_error::Diagnostic::message("invalid Whisper token sequence"));
        }

        let [batch, _, hidden] = audio.dims();

        if batch != 1 || hidden != self.config.d_model {
            return Err(nim_error::Diagnostic::message("invalid Whisper encoder output"));
        }

        let audio = audio.clone().to_device(&self.device);
        let seq = tokens.len();
        let ids = Tensor::<2, Int>::from_data(
            TensorData::new(tokens.iter().map(|id| *id as i64).collect(), [1, seq]),
            &self.device,
        );
        let positions = as_f32(self.positions.value()?)
            .slice([0..seq, 0..hidden])
            .unsqueeze_dim::<3>(0);
        let mut output = module::embedding(as_f32(self.words.value()?), ids) + positions;
        let mask = (0..seq)
            .flat_map(|query| (0..seq).map(move |key| if key > query { f32::NEG_INFINITY } else { 0.0 }))
            .collect::<Vec<_>>();
        let mask = Tensor::<4>::from_data(TensorData::new(mask, [1, 1, seq, seq]), &self.device);

        for block in &self.decoder {
            output = block.forward(output, Some(&audio), Some(&mask))?;
        }

        let output = self.decoder_norm.forward(output)?.slice([0..1, seq - 1..seq, 0..hidden]);
        let logits = linear(output, self.words.value()?, None);
        Ok(logits.squeeze_dim::<2>(1))
    }
}

impl Conv {
    fn new(weights: &Weights, name: &str, input: usize, output: usize, stride: usize) -> nim_error::Result<Self> {
        let shape = [output, input, 3];
        let (weight, repeats) = weights.convolution_weight(&format!("{name}.weight"), shape)?;
        Ok(Self {
            weight,
            bias: weights.parameter(&format!("{name}.bias"), [output], false)?,
            shape,
            repeats,
            stride,
        })
    }

    fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let device = input.device();
        let (weight, dtype) = convolution_weight(&self.weight, self.shape, self.repeats, &device)?;
        let bias = self.bias.value()?;

        checked_operation(&device, dtype, "1D convolution (compute dtype)", || {
            as_f32(module::conv1d(
                input.cast(dtype),
                weight,
                Some(bias.dequantize().cast(dtype)),
                ConvOptions::new([self.stride], [1], [1], 1),
            ))
        })
    }
}

impl Block {
    fn new(weights: &Weights, name: &str, hidden: usize, heads: usize, cross: bool) -> nim_error::Result<Self> {
        Ok(Self {
            attention_norm: EncoderNorm::new(weights, &format!("{name}.self_attn_layer_norm"), hidden, 1e-5)?,
            attention: Attention::new(weights, &format!("{name}.self_attn"), hidden, heads)?,
            cross: if cross {
                Some((
                    EncoderNorm::new(weights, &format!("{name}.encoder_attn_layer_norm"), hidden, 1e-5)?,
                    Attention::new(weights, &format!("{name}.encoder_attn"), hidden, heads)?,
                ))
            } else {
                None
            },
            final_norm: EncoderNorm::new(weights, &format!("{name}.final_layer_norm"), hidden, 1e-5)?,
            first: DecoderLinear::new(weights, &format!("{name}.fc1"), hidden, hidden * 4, true)?,
            second: DecoderLinear::new(weights, &format!("{name}.fc2"), hidden * 4, hidden, true)?,
        })
    }

    fn forward(&self, input: Tensor<3>, encoder: Option<&Tensor<3>>, mask: Option<&Tensor<4>>) -> nim_error::Result<Tensor<3>> {
        let hidden = self
            .attention
            .forward(self.attention_norm.forward(input.clone())?, None, mask)?
            + input;
        let hidden = match (&self.cross, encoder) {
            (Some((norm, attention)), Some(encoder)) => {
                attention.forward(norm.forward(hidden.clone())?, Some(encoder), None)? + hidden
            }

            _ => hidden,
        };

        let feed_forward = self.second.forward(activation::gelu_approximate(
            self.first.forward(self.final_norm.forward(hidden.clone())?)?,
        ))?;
        Ok(feed_forward + hidden)
    }
}

impl Attention {
    fn new(weights: &Weights, name: &str, hidden: usize, heads: usize) -> nim_error::Result<Self> {
        Ok(Self {
            query: DecoderLinear::new(weights, &format!("{name}.q_proj"), hidden, hidden, true)?,
            key: DecoderLinear::new(weights, &format!("{name}.k_proj"), hidden, hidden, false)?,
            value: DecoderLinear::new(weights, &format!("{name}.v_proj"), hidden, hidden, true)?,
            output: DecoderLinear::new(weights, &format!("{name}.out_proj"), hidden, hidden, true)?,
            heads,
        })
    }

    fn forward(&self, input: Tensor<3>, encoder: Option<&Tensor<3>>, mask: Option<&Tensor<4>>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, hidden] = input.dims();
        let size = hidden / self.heads;
        let context = encoder.cloned().unwrap_or_else(|| input.clone());
        let length = context.dims()[1];
        let query = self
            .query
            .forward(input)?
            .reshape([batch, seq, self.heads, size])
            .swap_dims(1, 2);
        let key = self
            .key
            .forward(context.clone())?
            .reshape([batch, length, self.heads, size])
            .swap_dims(1, 2);
        let value = self
            .value
            .forward(context)?
            .reshape([batch, length, self.heads, size])
            .swap_dims(1, 2);
        let mut scores = query.matmul(key.swap_dims(2, 3)) / (size as f32).sqrt();

        if let Some(mask) = mask {
            scores = scores + mask.clone();
        }

        let output = activation::softmax(scores, 3)
            .matmul(value)
            .swap_dims(1, 2)
            .reshape([batch, seq, hidden]);
        self.output.forward(output)
    }
}
