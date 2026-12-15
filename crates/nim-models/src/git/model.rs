use burn::tensor::{Device, Int, Tensor, TensorData, activation, module, ops::ConvOptions};

use crate::bf16_storage::StoredWeight;
use crate::encoder::{EncoderLinear, EncoderNorm, as_f32, checked_operation, convolution_weight};
use crate::weights::Weights;

use super::config::{GitConfig, GitVisionActivation};

pub struct GitModel {
    device: Device,
    config: GitConfig,
    patch: StoredWeight<2>,
    patch_shape: [usize; 4],
    patch_repeats: usize,
    class: StoredWeight<1>,
    image_positions: StoredWeight<2>,
    pre: EncoderNorm,
    vision_layers: Vec<Layer>,
    post: EncoderNorm,
    projection: EncoderLinear,
    projection_norm: EncoderNorm,
    words: StoredWeight<2>,
    positions: StoredWeight<2>,
    text_norm: EncoderNorm,
    text_layers: Vec<Layer>,
    output: EncoderLinear,
}

struct Layer {
    attention: Attention,
    first_norm: EncoderNorm,
    second_norm: EncoderNorm,
    first: EncoderLinear,
    second: EncoderLinear,
    vision: Option<GitVisionActivation>,
}

struct Attention {
    query: EncoderLinear,
    key: EncoderLinear,
    value: EncoderLinear,
    output: EncoderLinear,
    heads: usize,
}

impl GitModel {
    pub fn new(weights: &Weights, config: &GitConfig, device: Device) -> nim_error::Result<Self> {
        let vision = &config.vision_config;

        if vision.patch_size == 0
            || config.bos_token_id as usize >= config.vocab_size
            || config.eos_token_id as usize >= config.vocab_size
            || vision.hidden_size != config.hidden_size
            || vision.num_attention_heads == 0
            || config.num_attention_heads == 0
            || !vision.hidden_size.is_multiple_of(vision.num_attention_heads)
            || !config.hidden_size.is_multiple_of(config.num_attention_heads)
        {
            return Err(nim_error::Diagnostic::message("invalid GIT configuration"));
        }

        let image = "git.image_encoder.vision_model";
        let shape = [vision.hidden_size, vision.num_channels, vision.patch_size, vision.patch_size];
        let (patch, patch_repeats) = weights.convolution_weight(&format!("{image}.embeddings.patch_embedding.weight"), shape)?;
        let mut vision_layers = Vec::new();
        let mut text_layers = Vec::new();

        for index in 0..vision.num_hidden_layers {
            vision_layers.push(Layer::new_vision(
                weights,
                &format!("{image}.encoder.layers.{index}"),
                config,
            )?);
        }

        for index in 0..config.num_hidden_layers {
            text_layers.push(Layer::new_text(weights, &format!("git.encoder.layer.{index}"), config)?);
        }

        let image_tokens = (vision.image_size / vision.patch_size).pow(2) + 1;
        Ok(Self {
            device,
            config: config.clone(),
            patch,
            patch_shape: shape,
            patch_repeats,
            class: weights.parameter(&format!("{image}.embeddings.class_embedding"), [vision.hidden_size], false)?,
            image_positions: weights.parameter(
                &format!("{image}.embeddings.position_embedding.weight"),
                [image_tokens, vision.hidden_size],
                true,
            )?,
            pre: EncoderNorm::new(
                weights,
                &format!("{image}.pre_layrnorm"),
                vision.hidden_size,
                vision.layer_norm_eps,
            )?,
            vision_layers,
            post: EncoderNorm::new(
                weights,
                &format!("{image}.post_layernorm"),
                vision.hidden_size,
                vision.layer_norm_eps,
            )?,
            projection: EncoderLinear::new(
                weights,
                "git.visual_projection.visual_projection.0",
                config.hidden_size,
                config.hidden_size,
            )?,
            projection_norm: EncoderNorm::new(
                weights,
                "git.visual_projection.visual_projection.1",
                config.hidden_size,
                vision.layer_norm_eps,
            )?,
            words: weights.parameter(
                "git.embeddings.word_embeddings.weight",
                [config.vocab_size, config.hidden_size],
                true,
            )?,
            positions: weights.parameter(
                "git.embeddings.position_embeddings.weight",
                [config.max_position_embeddings, config.hidden_size],
                true,
            )?,
            text_norm: EncoderNorm::new(weights, "git.embeddings.LayerNorm", config.hidden_size, config.layer_norm_eps)?,
            text_layers,
            output: EncoderLinear::new(weights, "output", config.hidden_size, config.vocab_size)?,
        })
    }

    pub fn vision(&self, input: Tensor<4>) -> nim_error::Result<Tensor<3>> {
        let [batch, channels, height, width] = input.dims();

        if channels != self.patch_shape[1] || height != self.config.vision_config.image_size || width != height {
            return Err(nim_error::Diagnostic::message("invalid GIT image dimensions"));
        }

        let image = input.to_device(&self.device);
        let device = image.device();
        let (weight, dtype) = convolution_weight(&self.patch, self.patch_shape, self.patch_repeats, &device)?;
        let size = self.config.vision_config.patch_size;
        let patches = checked_operation(&device, dtype, "2D convolution (compute dtype)", || {
            as_f32(module::conv2d(
                image.cast(dtype),
                weight,
                None,
                ConvOptions::new([size; 2], [0; 2], [1; 2], 1),
            ))
        })?;

        let [_, hidden, h, w] = patches.dims();
        let patches = patches.reshape([batch, hidden, h * w]).swap_dims(1, 2);
        let class = as_f32(self.class.value()?).reshape([1, 1, hidden]).repeat_dim(0, batch);
        let mut output = self
            .pre
            .forward(Tensor::cat(vec![class, patches], 1) + as_f32(self.image_positions.value()?).unsqueeze_dim::<3>(0))?;

        for layer in &self.vision_layers {
            output = layer.forward(output, None)?;
        }

        output = self
            .projection_norm
            .forward(self.projection.forward(self.post.forward(output)?)?)?;
        Ok(output)
    }

    pub fn logits(&self, visual: &Tensor<3>, tokens: &[u32]) -> nim_error::Result<Tensor<2>> {
        if tokens.is_empty()
            || tokens.len() > self.config.max_position_embeddings
            || tokens.iter().any(|id| *id as usize >= self.config.vocab_size)
        {
            return Err(nim_error::Diagnostic::message("invalid GIT token sequence"));
        }

        let [batch, image_tokens, hidden] = visual.dims();
        let expected = (self.config.vision_config.image_size / self.config.vision_config.patch_size).pow(2) + 1;

        if batch != 1 || image_tokens != expected || hidden != self.config.hidden_size {
            return Err(nim_error::Diagnostic::message("invalid GIT visual features"));
        }

        let visual = visual.clone().to_device(&self.device);
        let seq = tokens.len();
        let ids = Tensor::<2, Int>::from_data(
            TensorData::new(tokens.iter().map(|id| *id as i64).collect(), [1, seq]),
            &self.device,
        );
        let positions = as_f32(self.positions.value()?)
            .slice([0..seq, 0..hidden])
            .unsqueeze_dim::<3>(0);
        let text = self
            .text_norm
            .forward(module::embedding(as_f32(self.words.value()?), ids) + positions)?;
        let mut output = Tensor::cat(vec![visual, text], 1);
        let length = image_tokens + seq;
        let mask = (0..length)
            .flat_map(|row| {
                (0..length).map(move |col| {
                    if col < image_tokens || (row >= image_tokens && col <= row) {
                        0.0
                    } else {
                        f32::NEG_INFINITY
                    }
                })
            })
            .collect::<Vec<_>>();
        let mask = Tensor::<4>::from_data(TensorData::new(mask, [1, 1, length, length]), &self.device);

        for layer in &self.text_layers {
            output = layer.forward(output, Some(&mask))?;
        }

        let output = self
            .output
            .forward(output)?
            .slice([0..1, length - 1..length, 0..self.config.vocab_size]);
        Ok(output.squeeze_dim::<2>(1))
    }
}

impl Layer {
    fn new_vision(weights: &Weights, name: &str, config: &GitConfig) -> nim_error::Result<Self> {
        let c = &config.vision_config;
        let attention = format!("{name}.self_attn");
        Ok(Self {
            attention: Attention::new(
                weights,
                [
                    &format!("{attention}.q_proj"),
                    &format!("{attention}.k_proj"),
                    &format!("{attention}.v_proj"),
                    &format!("{attention}.out_proj"),
                ],
                c.hidden_size,
                c.num_attention_heads,
            )?,
            first_norm: EncoderNorm::new(weights, &format!("{name}.layer_norm1"), c.hidden_size, c.layer_norm_eps)?,
            second_norm: EncoderNorm::new(weights, &format!("{name}.layer_norm2"), c.hidden_size, c.layer_norm_eps)?,
            first: EncoderLinear::new(weights, &format!("{name}.mlp.fc1"), c.hidden_size, c.intermediate_size)?,
            second: EncoderLinear::new(weights, &format!("{name}.mlp.fc2"), c.intermediate_size, c.hidden_size)?,
            vision: Some(c.hidden_act),
        })
    }

    fn new_text(weights: &Weights, name: &str, c: &GitConfig) -> nim_error::Result<Self> {
        Ok(Self {
            attention: Attention::new(
                weights,
                [
                    &format!("{name}.attention.self.query"),
                    &format!("{name}.attention.self.key"),
                    &format!("{name}.attention.self.value"),
                    &format!("{name}.attention.output.dense"),
                ],
                c.hidden_size,
                c.num_attention_heads,
            )?,
            first_norm: EncoderNorm::new(
                weights,
                &format!("{name}.attention.output.LayerNorm"),
                c.hidden_size,
                c.layer_norm_eps,
            )?,
            second_norm: EncoderNorm::new(weights, &format!("{name}.output.LayerNorm"), c.hidden_size, c.layer_norm_eps)?,
            first: EncoderLinear::new(
                weights,
                &format!("{name}.intermediate.dense"),
                c.hidden_size,
                c.intermediate_size,
            )?,
            second: EncoderLinear::new(weights, &format!("{name}.output.dense"), c.intermediate_size, c.hidden_size)?,
            vision: None,
        })
    }

    fn forward(&self, input: Tensor<3>, mask: Option<&Tensor<4>>) -> nim_error::Result<Tensor<3>> {
        if let Some(activation) = self.vision {
            let hidden = self.attention.forward(self.first_norm.forward(input.clone())?, mask)? + input;
            let feed = self.first.forward(self.second_norm.forward(hidden.clone())?)?;
            let feed = match activation {
                GitVisionActivation::QuickGelu => feed.clone() * activation::sigmoid(feed * 1.702),
                GitVisionActivation::Gelu => activation::gelu(feed),
                GitVisionActivation::GeluNew | GitVisionActivation::GeluPytorchTanh => activation::gelu_approximate(feed),
            };

            let feed = self.second.forward(feed)?;

            Ok(hidden + feed)
        } else {
            let hidden = self
                .first_norm
                .forward(self.attention.forward(input.clone(), mask)? + input)?;
            let feed = self.second.forward(activation::gelu(self.first.forward(hidden.clone())?))?;
            self.second_norm.forward(hidden + feed)
        }
    }
}

impl Attention {
    fn new(weights: &Weights, names: [&str; 4], hidden: usize, heads: usize) -> nim_error::Result<Self> {
        Ok(Self {
            query: EncoderLinear::new(weights, names[0], hidden, hidden)?,
            key: EncoderLinear::new(weights, names[1], hidden, hidden)?,
            value: EncoderLinear::new(weights, names[2], hidden, hidden)?,
            output: EncoderLinear::new(weights, names[3], hidden, hidden)?,
            heads,
        })
    }

    fn forward(&self, input: Tensor<3>, mask: Option<&Tensor<4>>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, hidden] = input.dims();
        let size = hidden / self.heads;
        let q = self
            .query
            .forward(input.clone())?
            .reshape([batch, seq, self.heads, size])
            .swap_dims(1, 2);
        let k = self
            .key
            .forward(input.clone())?
            .reshape([batch, seq, self.heads, size])
            .swap_dims(1, 2);
        let v = self
            .value
            .forward(input)?
            .reshape([batch, seq, self.heads, size])
            .swap_dims(1, 2);
        let mut scores = q.matmul(k.swap_dims(2, 3)) / (size as f32).sqrt();

        if let Some(mask) = mask {
            scores = scores + mask.clone();
        }

        self.output.forward(
            activation::softmax(scores, 3)
                .matmul(v)
                .swap_dims(1, 2)
                .reshape([batch, seq, hidden]),
        )
    }
}
