use burn::tensor::{
    DType, Device, Tensor, TensorData, activation, module,
    ops::{ConvOptions, MaxPoolOptions, PadMode},
};

use crate::bf16_storage::StoredWeight;
use crate::encoder::{EncoderLinear, EncoderNorm, as_f32, checked_operation, convolution_weight};
use crate::weights::Weights;

use super::config::DetrConfig;

pub struct DetrModel {
    device: Device,
    config: DetrConfig,
    stem: Conv,
    stem_norm: Norm,
    blocks: Vec<Bottleneck>,
    projection: Conv,
    queries: StoredWeight<2>,
    encoder: Vec<Transformer>,
    decoder: Vec<Transformer>,
    norm: EncoderNorm,
    classifier: EncoderLinear,
    boxes: [EncoderLinear; 3],
}

struct Conv {
    weight: StoredWeight<2>,
    bias: Option<StoredWeight<1>>,
    shape: [usize; 4],
    repeats: usize,
    stride: usize,
}

enum Norm {
    Ready {
        scale: Tensor<1>,
        bias: Tensor<1>,
    },
    Dynamic {
        weight: StoredWeight<1>,
        bias: StoredWeight<1>,
        mean: StoredWeight<1>,
        variance: StoredWeight<1>,
    },
}

struct Bottleneck {
    first: Conv,
    first_norm: Norm,
    second: Conv,
    second_norm: Norm,
    third: Conv,
    third_norm: Norm,
    downsample: Option<(Conv, Norm)>,
}

struct Transformer {
    attention: Attention,
    attention_norm: EncoderNorm,
    cross: Option<(Attention, EncoderNorm)>,
    first: EncoderLinear,
    second: EncoderLinear,
    norm: EncoderNorm,
}

struct Attention {
    query: EncoderLinear,
    key: EncoderLinear,
    value: EncoderLinear,
    output: EncoderLinear,
    heads: usize,
}

impl DetrModel {
    pub fn new(weights: &Weights, config: &DetrConfig, device: Device) -> nim_error::Result<Self> {
        config.validate()?;
        let root = "model.backbone.conv_encoder.model";
        let mut blocks = Vec::new();
        let mut input = 64;

        for (stage, (channels, count)) in [(64, 3), (128, 4), (256, 6), (512, 3)].into_iter().enumerate() {
            for index in 0..count {
                let stride = if stage > 0 && index == 0 { 2 } else { 1 };
                let name = format!("{root}.layer{}.{}", stage + 1, index);
                blocks.push(Bottleneck::new(weights, &name, input, channels, stride)?);
                input = channels * 4;
            }
        }

        let mut encoder = Vec::new();
        let mut decoder = Vec::new();

        for index in 0..config.encoder_layers {
            encoder.push(Transformer::new(
                weights,
                &format!("model.encoder.layers.{index}"),
                config,
                false,
            )?);
        }

        for index in 0..config.decoder_layers {
            decoder.push(Transformer::new(
                weights,
                &format!("model.decoder.layers.{index}"),
                config,
                true,
            )?);
        }

        Ok(Self {
            device,
            config: config.clone(),
            stem: Conv::new(weights, &format!("{root}.conv1"), 3, 64, 7, 2, false)?,
            stem_norm: Norm::new(weights, &format!("{root}.bn1"), 64)?,
            blocks,
            projection: Conv::new(weights, "model.input_projection", 2048, config.d_model, 1, 1, true)?,
            queries: weights.parameter(
                "model.query_position_embeddings.weight",
                [config.num_queries, config.d_model],
                true,
            )?,
            encoder,
            decoder,
            norm: EncoderNorm::new(weights, "model.decoder.layernorm", config.d_model, 1e-5)?,
            classifier: EncoderLinear::new(weights, "class_labels_classifier", config.d_model, config.num_classes() + 1)?,
            boxes: [
                EncoderLinear::new(weights, "bbox_predictor.layers.0", config.d_model, config.d_model)?,
                EncoderLinear::new(weights, "bbox_predictor.layers.1", config.d_model, config.d_model)?,
                EncoderLinear::new(weights, "bbox_predictor.layers.2", config.d_model, 4)?,
            ],
        })
    }

    pub fn forward(&self, input: Tensor<4>) -> nim_error::Result<(Tensor<3>, Tensor<3>)> {
        let [batch, channels, height, width] = input.dims();

        if batch != 1 || channels != 3 || height == 0 || width == 0 {
            return Err(nim_error::Diagnostic::message("DETR expects one nonempty RGB image"));
        }

        let input_tensor = input.to_device(&self.device);
        let output = activation::relu(self.stem_norm.forward(self.stem.forward(input_tensor)?)?);
        let output = output.pad([(1, 1), (1, 1)], PadMode::Constant(0.0));
        let mut output = module::max_pool2d(output, MaxPoolOptions::new([3, 3]).with_stride([2, 2]));

        for block in &self.blocks {
            output = block.forward(output)?;
        }

        let [batch, _, height, width] = output.dims();
        let positions = positions(height, width, self.config.d_model, &self.device);
        let mut memory = self
            .projection
            .forward(output)?
            .reshape([batch, self.config.d_model, height * width])
            .swap_dims(1, 2);

        for layer in &self.encoder {
            memory = layer.encode(memory, &positions)?;
        }

        let queries = as_f32(self.queries.value()?).unsqueeze_dim::<3>(0);
        let mut output = Tensor::<3>::zeros([batch, self.config.num_queries, self.config.d_model], &self.device);

        for layer in &self.decoder {
            output = layer.decode(output, &queries, &memory, &positions)?;
        }

        let output = self.norm.forward(output)?;
        let logits = self.classifier.forward(output.clone())?;
        let boxes = activation::relu(self.boxes[0].forward(output)?);
        let boxes = activation::relu(self.boxes[1].forward(boxes)?);
        let boxes = activation::sigmoid(self.boxes[2].forward(boxes)?);
        Ok((logits, boxes))
    }
}

impl Conv {
    fn new(
        weights: &Weights,
        name: &str,
        input: usize,
        output: usize,
        kernel: usize,
        stride: usize,
        bias: bool,
    ) -> nim_error::Result<Self> {
        let shape = [output, input, kernel, kernel];
        let (weight, repeats) = weights.convolution_weight(&format!("{name}.weight"), shape)?;
        Ok(Self {
            weight,
            bias: if bias {
                Some(weights.parameter(&format!("{name}.bias"), [output], false)?)
            } else {
                None
            },
            shape,
            repeats,
            stride,
        })
    }

    fn forward(&self, input: Tensor<4>) -> nim_error::Result<Tensor<4>> {
        let device = input.device();
        let (weight, dtype) = convolution_weight(&self.weight, self.shape, self.repeats, &device)?;
        let padding = self.shape[2] / 2;
        let bias = self.bias.as_ref().map(StoredWeight::value).transpose()?;

        checked_operation(&device, dtype, "2D convolution (compute dtype)", || {
            as_f32(module::conv2d(
                input.cast(dtype),
                weight,
                bias.map(|bias| bias.dequantize().cast(dtype)),
                ConvOptions::new([self.stride; 2], [padding; 2], [1; 2], 1),
            ))
        })
    }
}

impl Norm {
    fn new(weights: &Weights, name: &str, channels: usize) -> nim_error::Result<Self> {
        let weight = weights.parameter(&format!("{name}.weight"), [channels], false)?;
        let bias = weights.parameter(&format!("{name}.bias"), [channels], false)?;
        let mean = weights.parameter(&format!("{name}.running_mean"), [channels], false)?;
        let variance = weights.parameter(&format!("{name}.running_var"), [channels], false)?;

        if [&weight, &bias, &mean, &variance]
            .iter()
            .any(|value| value.dtype() != DType::F32)
        {
            return Ok(Self::Dynamic {
                weight,
                bias,
                mean,
                variance,
            });
        }

        let scale = as_f32(weight.value()?) / (as_f32(variance.value()?) + 1e-5).sqrt();
        let bias = as_f32(bias.value()?) - as_f32(mean.value()?) * scale.clone();
        Ok(Self::Ready { scale, bias })
    }

    fn forward(&self, input: Tensor<4>) -> nim_error::Result<Tensor<4>> {
        let (scale, bias) = match self {
            Self::Ready { scale, bias } => (scale.clone(), bias.clone()),
            Self::Dynamic {
                weight,
                bias,
                mean,
                variance,
            } => {
                let scale = as_f32(weight.value()?) / (as_f32(variance.value()?) + 1e-5).sqrt();
                let bias = as_f32(bias.value()?) - as_f32(mean.value()?) * scale.clone();
                (scale, bias)
            }
        };

        Ok(input * scale.unsqueeze_dims::<4>(&[0, 2, 3]) + bias.unsqueeze_dims::<4>(&[0, 2, 3]))
    }
}

impl Bottleneck {
    fn new(weights: &Weights, name: &str, input: usize, channels: usize, stride: usize) -> nim_error::Result<Self> {
        let output = channels * 4;
        Ok(Self {
            first: Conv::new(weights, &format!("{name}.conv1"), input, channels, 1, 1, false)?,
            first_norm: Norm::new(weights, &format!("{name}.bn1"), channels)?,
            second: Conv::new(weights, &format!("{name}.conv2"), channels, channels, 3, stride, false)?,
            second_norm: Norm::new(weights, &format!("{name}.bn2"), channels)?,
            third: Conv::new(weights, &format!("{name}.conv3"), channels, output, 1, 1, false)?,
            third_norm: Norm::new(weights, &format!("{name}.bn3"), output)?,
            downsample: if stride != 1 || input != output {
                Some((
                    Conv::new(weights, &format!("{name}.downsample.0"), input, output, 1, stride, false)?,
                    Norm::new(weights, &format!("{name}.downsample.1"), output)?,
                ))
            } else {
                None
            },
        })
    }

    fn forward(&self, input: Tensor<4>) -> nim_error::Result<Tensor<4>> {
        let output = activation::relu(self.first_norm.forward(self.first.forward(input.clone())?)?);
        let output = activation::relu(self.second_norm.forward(self.second.forward(output)?)?);
        let output = self.third_norm.forward(self.third.forward(output)?)?;
        let residual = match &self.downsample {
            Some((conv, norm)) => norm.forward(conv.forward(input)?)?,
            None => input,
        };

        Ok(activation::relu(output + residual))
    }
}

impl Transformer {
    fn new(weights: &Weights, name: &str, config: &DetrConfig, decoder: bool) -> nim_error::Result<Self> {
        let hidden = config.d_model;
        let (heads, intermediate) = if decoder {
            (config.decoder_attention_heads, config.decoder_ffn_dim)
        } else {
            (config.encoder_attention_heads, config.encoder_ffn_dim)
        };

        Ok(Self {
            attention: Attention::new(weights, &format!("{name}.self_attn"), hidden, heads)?,
            attention_norm: EncoderNorm::new(weights, &format!("{name}.self_attn_layer_norm"), hidden, 1e-5)?,
            cross: if decoder {
                Some((
                    Attention::new(weights, &format!("{name}.encoder_attn"), hidden, heads)?,
                    EncoderNorm::new(weights, &format!("{name}.encoder_attn_layer_norm"), hidden, 1e-5)?,
                ))
            } else {
                None
            },
            first: EncoderLinear::new(weights, &format!("{name}.fc1"), hidden, intermediate)?,
            second: EncoderLinear::new(weights, &format!("{name}.fc2"), intermediate, hidden)?,
            norm: EncoderNorm::new(weights, &format!("{name}.final_layer_norm"), hidden, 1e-5)?,
        })
    }

    fn encode(&self, input: Tensor<3>, positions: &Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let query = input.clone() + positions.clone();
        let output = self
            .attention_norm
            .forward(self.attention.forward(query.clone(), query, input.clone())? + input)?;
        let ff = self.second.forward(activation::relu(self.first.forward(output.clone())?))?;
        self.norm.forward(output + ff)
    }

    fn decode(
        &self,
        input: Tensor<3>,
        queries: &Tensor<3>,
        memory: &Tensor<3>,
        positions: &Tensor<3>,
    ) -> nim_error::Result<Tensor<3>> {
        let query = input.clone() + queries.clone();
        let output = self
            .attention_norm
            .forward(self.attention.forward(query.clone(), query, input.clone())? + input)?;
        let (attention, norm) = self.cross.as_ref().expect("decoder has cross attention");
        let cross = attention.forward(
            output.clone() + queries.clone(),
            memory.clone() + positions.clone(),
            memory.clone(),
        )?;
        let output = norm.forward(output + cross)?;
        let ff = self.second.forward(activation::relu(self.first.forward(output.clone())?))?;
        self.norm.forward(output + ff)
    }
}

impl Attention {
    fn new(weights: &Weights, name: &str, hidden: usize, heads: usize) -> nim_error::Result<Self> {
        Ok(Self {
            query: EncoderLinear::new(weights, &format!("{name}.q_proj"), hidden, hidden)?,
            key: EncoderLinear::new(weights, &format!("{name}.k_proj"), hidden, hidden)?,
            value: EncoderLinear::new(weights, &format!("{name}.v_proj"), hidden, hidden)?,
            output: EncoderLinear::new(weights, &format!("{name}.out_proj"), hidden, hidden)?,
            heads,
        })
    }

    fn forward(&self, queries: Tensor<3>, keys: Tensor<3>, values: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, hidden] = queries.dims();
        let length = keys.dims()[1];
        let size = hidden / self.heads;
        let query = self
            .query
            .forward(queries)?
            .reshape([batch, seq, self.heads, size])
            .swap_dims(1, 2);
        let key = self
            .key
            .forward(keys)?
            .reshape([batch, length, self.heads, size])
            .swap_dims(1, 2);
        let value = self
            .value
            .forward(values)?
            .reshape([batch, length, self.heads, size])
            .swap_dims(1, 2);
        let scores = query.matmul(key.swap_dims(2, 3)) / (size as f32).sqrt();
        self.output.forward(
            activation::softmax(scores, 3)
                .matmul(value)
                .swap_dims(1, 2)
                .reshape([batch, seq, hidden]),
        )
    }
}

fn positions(height: usize, width: usize, dim: usize, device: &Device) -> Tensor<3> {
    let half = dim / 2;
    let mut values = Vec::with_capacity(height * width * dim);

    for y in 0..height {
        for x in 0..width {
            for coordinate in [
                (y + 1) as f32 / (height as f32 + 1e-6),
                (x + 1) as f32 / (width as f32 + 1e-6),
            ] {
                for channel in 0..half {
                    let divisor = 10000f32.powf((2 * (channel / 2)) as f32 / half as f32);
                    let angle = coordinate * std::f32::consts::TAU / divisor;
                    values.push(if channel.is_multiple_of(2) { angle.sin() } else { angle.cos() });
                }
            }
        }
    }

    Tensor::from_data(TensorData::new(values, [1, height * width, dim]), device)
}
