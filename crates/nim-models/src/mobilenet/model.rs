use burn::tensor::{DType, Device, Tensor, module, ops::ConvOptions};

use crate::bf16_storage::StoredWeight;
use crate::encoder::{EncoderLinear, as_f32, checked_operation, convolution_weight};
use crate::weights::Weights;

use super::config::MobileNetConfig;

pub struct MobileNetModel {
    device: Device,
    stem: Stem,
    layers: Vec<Block>,
    head: Layer,
    classifier: EncoderLinear,
}

struct Stem {
    first: Layer,
    expand: Option<Layer>,
    depthwise: Layer,
    reduce: Layer,
}

struct Block {
    expand: Layer,
    depthwise: Layer,
    reduce: Layer,
    residual: bool,
}

struct Layer {
    weight: StoredWeight<2>,
    repeats: usize,
    shape: [usize; 4],
    norm: Norm,
    stride: usize,
    groups: usize,
    activation: bool,
    tf_padding: bool,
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
        epsilon: f64,
    },
}

impl MobileNetModel {
    pub fn new(weights: &Weights, config: &MobileNetConfig, device: Device, labels: usize) -> nim_error::Result<Self> {
        if config.depth_divisible_by == 0
            || config.num_channels == 0
            || config.output_stride == 0
            || !config.depth_multiplier.is_finite()
            || config.depth_multiplier <= 0.0
            || !config.expand_ratio.is_finite()
            || config.expand_ratio <= 0.0
            || !config.layer_norm_eps.is_finite()
            || config.layer_norm_eps <= 0.0
        {
            return Err(nim_error::Diagnostic::message("invalid MobileNet configuration"));
        }

        let channels =
            [16, 24, 24, 32, 32, 32, 64, 64, 64, 64, 96, 96, 96, 160, 160, 160, 320].map(|value| config.channels(value));
        let expanded = config.channels(32);
        let stem = Stem {
            first: Layer::new(
                weights,
                config,
                "mobilenet_v2.conv_stem.first_conv",
                config.num_channels,
                expanded,
                3,
                2,
                1,
                true,
            )?,
            expand: if config.first_layer_is_expansion {
                None
            } else {
                Some(Layer::new(
                    weights,
                    config,
                    "mobilenet_v2.conv_stem.expand_1x1",
                    expanded,
                    expanded,
                    1,
                    1,
                    1,
                    true,
                )?)
            },
            depthwise: Layer::new(
                weights,
                config,
                "mobilenet_v2.conv_stem.conv_3x3",
                expanded,
                expanded,
                3,
                1,
                expanded,
                true,
            )?,
            reduce: Layer::new(
                weights,
                config,
                "mobilenet_v2.conv_stem.reduce_1x1",
                expanded,
                channels[0],
                1,
                1,
                1,
                false,
            )?,
        };

        let mut current_stride = 2;
        let mut layers = Vec::new();

        for (index, stride) in [2, 1, 2, 1, 1, 2, 1, 1, 1, 1, 1, 1, 2, 1, 1, 1].into_iter().enumerate() {
            let stride = if current_stride == config.output_stride { 1 } else { stride };
            current_stride *= stride;
            let input = channels[index];
            let output = channels[index + 1];
            let expanded = config.channels((input as f64 * config.expand_ratio).round() as usize);
            let name = format!("mobilenet_v2.layer.{index}");
            layers.push(Block {
                expand: Layer::new(weights, config, &format!("{name}.expand_1x1"), input, expanded, 1, 1, 1, true)?,
                depthwise: Layer::new(
                    weights,
                    config,
                    &format!("{name}.conv_3x3"),
                    expanded,
                    expanded,
                    3,
                    stride,
                    expanded,
                    true,
                )?,
                reduce: Layer::new(
                    weights,
                    config,
                    &format!("{name}.reduce_1x1"),
                    expanded,
                    output,
                    1,
                    1,
                    1,
                    false,
                )?,
                residual: stride == 1 && input == output,
            });
        }

        Ok(Self {
            device,
            stem,
            layers,
            head: Layer::new(
                weights,
                config,
                "mobilenet_v2.conv_1x1",
                channels[16],
                config.output_channels(),
                1,
                1,
                1,
                true,
            )?,
            classifier: EncoderLinear::new(weights, "classifier", config.output_channels(), labels)?,
        })
    }

    pub fn forward(&self, input: Tensor<4>) -> nim_error::Result<Tensor<2>> {
        let mut hidden = input.to_device(&self.device);
        hidden = self.stem.first.forward(hidden)?;

        if let Some(expand) = &self.stem.expand {
            hidden = expand.forward(hidden)?;
        }

        hidden = self.stem.reduce.forward(self.stem.depthwise.forward(hidden)?)?;

        for layer in &self.layers {
            let residual = hidden.clone();
            hidden = layer
                .reduce
                .forward(layer.depthwise.forward(layer.expand.forward(hidden)?)?)?;

            if layer.residual {
                hidden = hidden + residual;
            }
        }

        hidden = self.head.forward(hidden)?.mean_dim(2).mean_dim(3);
        let [batch, channels, _, _] = hidden.dims();
        let logits = self.classifier.forward(hidden.reshape([batch, 1, channels]))?;
        let [batch, _, labels] = logits.dims();
        Ok(logits.reshape([batch, labels]))
    }
}

impl Layer {
    fn new(
        weights: &Weights,
        config: &MobileNetConfig,
        name: &str,
        input: usize,
        output: usize,
        kernel: usize,
        stride: usize,
        groups: usize,
        activation: bool,
    ) -> nim_error::Result<Self> {
        let shape = [output, input / groups, kernel, kernel];
        let (weight, repeats) = weights.convolution_weight(&format!("{name}.convolution.weight"), shape)?;
        let norm = format!("{name}.normalization");
        let gamma = weights.parameter(&format!("{norm}.weight"), [output], false)?;
        let beta = weights.parameter(&format!("{norm}.bias"), [output], false)?;
        let mean = weights.parameter(&format!("{norm}.running_mean"), [output], false)?;
        let variance = weights.parameter(&format!("{norm}.running_var"), [output], false)?;
        let norm = if [&gamma, &beta, &mean, &variance]
            .iter()
            .any(|value| value.dtype() != DType::F32)
        {
            Norm::Dynamic {
                weight: gamma,
                bias: beta,
                mean,
                variance,
                epsilon: config.layer_norm_eps,
            }
        } else {
            let scale = as_f32(gamma.value()?) / (as_f32(variance.value()?) + config.layer_norm_eps).sqrt();
            let bias = as_f32(beta.value()?) - as_f32(mean.value()?) * scale.clone();
            Norm::Ready { scale, bias }
        };

        Ok(Self {
            weight,
            repeats,
            shape,
            norm,
            stride,
            groups,
            activation,
            tf_padding: config.tf_padding,
        })
    }

    fn forward(&self, input: Tensor<4>) -> nim_error::Result<Tensor<4>> {
        let [_, _, height, width] = input.dims();
        let kernel = self.shape[2];
        let padding = |length: usize| {
            if length.is_multiple_of(self.stride) {
                kernel.saturating_sub(self.stride)
            } else {
                kernel.saturating_sub(length % self.stride)
            }
        };

        let vertical = if self.tf_padding { padding(height) } else { 0 };
        let horizontal = if self.tf_padding { padding(width) } else { 0 };
        let options = ConvOptions::new_with_padding(
            [self.stride; 2],
            [
                (vertical / 2, vertical - vertical / 2),
                (horizontal / 2, horizontal - horizontal / 2),
            ],
            [1, 1],
            self.groups,
        );
        let device = input.device();
        let (weight, dtype) = convolution_weight(&self.weight, self.shape, self.repeats, &device)?;

        let (scale, bias) = match &self.norm {
            Norm::Ready { scale, bias } => (scale.clone(), bias.clone()),
            Norm::Dynamic {
                weight,
                bias,
                mean,
                variance,
                epsilon,
            } => {
                let scale = as_f32(weight.value()?) / (as_f32(variance.value()?) + *epsilon).sqrt();
                let bias = as_f32(bias.value()?) - as_f32(mean.value()?) * scale.clone();
                (scale, bias)
            }
        };

        let output = checked_operation(&device, dtype, "2D convolution (compute dtype)", || {
            as_f32(module::conv2d(input.cast(dtype), weight, None, options))
        })?;

        let output = output * scale.unsqueeze_dims::<4>(&[0, 2, 3]) + bias.unsqueeze_dims::<4>(&[0, 2, 3]);

        Ok(if self.activation { output.clamp(0.0, 6.0) } else { output })
    }
}
