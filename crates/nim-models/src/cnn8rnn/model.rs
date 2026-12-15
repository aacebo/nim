use burn::tensor::{
    DType, Device, FloatDType, Tensor, TensorData, activation, module,
    ops::{AvgPoolOptions, ConvOptions, MaxPoolOptions},
};

use crate::bf16_storage::StoredWeight;
use crate::encoder::{EncoderLinear, as_f32, checked_operation, convolution_weight, is_cpu, linear};
use crate::weights::Weights;

use super::config::Cnn8RnnConfig;
use super::processor::Cnn8RnnProcessor;

pub struct Cnn8RnnModel {
    device: Device,
    processor: Cnn8RnnProcessor,
    norm: Norm,
    blocks: Vec<Block>,
    fc: EncoderLinear,
    forward: Gru,
    backward: Gru,
    classifier: EncoderLinear,
}

pub struct Conv {
    weight: StoredWeight<2>,
    shape: [usize; 4],
    repeats: usize,
}

pub enum Norm {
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

pub struct Gru {
    input: StoredWeight<2>,
    hidden: StoredWeight<2>,
    input_bias: StoredWeight<1>,
    hidden_bias: StoredWeight<1>,
    input_size: usize,
    size: usize,
}

struct Block {
    first: Conv,
    first_norm: Norm,
    second: Conv,
    second_norm: Norm,
}

impl Cnn8RnnModel {
    pub fn new(weights: &Weights, config: &Cnn8RnnConfig, device: Device) -> nim_error::Result<Self> {
        let filter = as_f32(
            weights
                .parameter("melspec_extractor.mel_scale.fb", [513, 64], false)?
                .value()?,
        )
        .try_into_data()
        .map_err(nim_error::Diagnostic::message)?
        .try_to_vec::<f32>()
        .map_err(nim_error::Diagnostic::message)?;
        let window = as_f32(
            weights
                .parameter("melspec_extractor.spectrogram.window", [1024], false)?
                .value()?,
        )
        .try_into_data()
        .map_err(nim_error::Diagnostic::message)?
        .try_to_vec::<f32>()
        .map_err(nim_error::Diagnostic::message)?;
        let mut blocks = Vec::new();

        for (index, (input, output)) in [(1, 64), (64, 128), (128, 256), (256, 512)].into_iter().enumerate() {
            let name = format!("conv_block{}", index + 1);
            blocks.push(Block {
                first: Conv::new(weights, &format!("{name}.conv1.weight"), input, output)?,
                first_norm: Norm::new(weights, &format!("{name}.bn1"), output)?,
                second: Conv::new(weights, &format!("{name}.conv2.weight"), output, output)?,
                second_norm: Norm::new(weights, &format!("{name}.bn2"), output)?,
            });
        }

        Ok(Self {
            device,
            processor: Cnn8RnnProcessor::new(filter.as_chunks::<64>().0.iter().map(|row| row.to_vec()).collect(), window),
            norm: Norm::new(weights, "bn0", 64)?,
            blocks,
            fc: EncoderLinear::new(weights, "fc1", 512, 512)?,
            forward: Gru::new(weights, "rnn", "_l0", 512, 256)?,
            backward: Gru::new(weights, "rnn", "_l0_reverse", 512, 256)?,
            classifier: EncoderLinear::new(weights, "fc_audioset", 512, config.classes_num)?,
        })
    }

    pub fn forward(&self, bytes: &[u8], config: &Cnn8RnnConfig) -> nim_error::Result<(Vec<f32>, f64)> {
        let (features, duration) = self.processor.features(bytes, config)?;
        let frames = features.len();

        if frames < 4 {
            return Err(nim_error::Diagnostic::message("audio is too short for the CNN model"));
        }

        let values = features.into_iter().flatten().collect::<Vec<_>>();
        let output = Tensor::<4>::from_data(TensorData::new(values, [1, 1, frames, 64]), &self.device);
        let mut output = self.norm.forward(output.swap_dims(1, 3))?.swap_dims(1, 3);

        for (index, block) in self.blocks.iter().enumerate() {
            output = activation::relu(block.first_norm.forward(block.first.forward(output)?)?);
            output = activation::relu(block.second_norm.forward(block.second.forward(output)?)?);
            let pool = if index < 2 { [2, 2] } else { [1, 2] };
            output = module::avg_pool2d(output.clone(), AvgPoolOptions::new(pool))
                + module::max_pool2d(output, MaxPoolOptions::new(pool));
        }

        let [batch, channels, frames, _] = output.dims();
        let output = output.mean_dim(3).reshape([batch, channels, frames]).swap_dims(1, 2);
        let output = activation::relu(self.fc.forward(output)?);
        let left = self.forward.forward(output.clone())?;
        let right = self.backward.forward(output.flip([1]))?.flip([1]);
        let output = activation::sigmoid(self.classifier.forward(Tensor::cat(vec![left, right], 2))?);
        let probabilities = output.clone().powf_scalar(2.0).sum_dim(1) / output.sum_dim(1);
        let values = probabilities
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)?;
        Ok((values, duration))
    }
}

impl Conv {
    pub fn new(weights: &Weights, name: &str, input: usize, output: usize) -> nim_error::Result<Self> {
        let shape = [output, input, 3, 3];
        let (weight, repeats) = weights.convolution_weight(name, shape)?;
        Ok(Self { weight, shape, repeats })
    }

    pub fn forward(&self, input: Tensor<4>) -> nim_error::Result<Tensor<4>> {
        let device = input.device();
        let (weight, dtype) = convolution_weight(&self.weight, self.shape, self.repeats, &device)?;

        checked_operation(&device, dtype, "2D convolution (compute dtype)", || {
            module::conv2d(input.cast(dtype), weight, None, ConvOptions::new([1, 1], [1, 1], [1, 1], 1)).cast(FloatDType::F32)
        })
    }
}

impl Norm {
    pub fn new(weights: &Weights, name: &str, channels: usize) -> nim_error::Result<Self> {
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

    pub fn forward(&self, input: Tensor<4>) -> nim_error::Result<Tensor<4>> {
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

impl Gru {
    pub fn new(weights: &Weights, name: &str, suffix: &str, input_size: usize, size: usize) -> nim_error::Result<Self> {
        Ok(Self {
            input: weights.parameter(&format!("{name}.weight_ih{suffix}"), [size * 3, input_size], true)?,
            hidden: weights.parameter(&format!("{name}.weight_hh{suffix}"), [size * 3, size], true)?,
            input_bias: weights.parameter(&format!("{name}.bias_ih{suffix}"), [size * 3], false)?,
            hidden_bias: weights.parameter(&format!("{name}.bias_hh{suffix}"), [size * 3], false)?,
            input_size,
            size,
        })
    }

    pub fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let [batch, frames, _] = input.dims();
        let mut state = Tensor::<2>::zeros([batch, self.size], &input.device());
        let (input_weight, input_bias) = affine_parameters(&self.input, &self.input_bias)?;
        let (hidden_weight, hidden_bias) = affine_parameters(&self.hidden, &self.hidden_bias)?;
        let mut output = Vec::with_capacity(frames);

        for frame in 0..frames {
            let values = input
                .clone()
                .slice([0..batch, frame..frame + 1, 0..self.input_size])
                .reshape([batch, self.input_size]);
            let values = affine(values, input_weight.clone(), input_bias.clone())?;
            let hidden = affine(state.clone(), hidden_weight.clone(), hidden_bias.clone())?;
            let size = self.size;
            let reset =
                activation::sigmoid(values.clone().slice([0..batch, 0..size]) + hidden.clone().slice([0..batch, 0..size]));
            let update = activation::sigmoid(
                values.clone().slice([0..batch, size..2 * size]) + hidden.clone().slice([0..batch, size..2 * size]),
            );
            let next = activation::tanh(
                values.slice([0..batch, 2 * size..3 * size]) + reset * hidden.slice([0..batch, 2 * size..3 * size]),
            );
            state = update.clone() * state + (1.0 - update) * next;
            output.push(state.clone().unsqueeze_dim::<3>(1));
        }

        Ok(Tensor::cat(output, 1))
    }

    pub fn step(&self, input: Tensor<2>, state: Tensor<2>) -> nim_error::Result<Tensor<2>> {
        let batch = input.dims()[0];
        let size = self.size;
        let (input_weight, input_bias) = affine_parameters(&self.input, &self.input_bias)?;
        let (hidden_weight, hidden_bias) = affine_parameters(&self.hidden, &self.hidden_bias)?;
        let values = affine(input, input_weight, input_bias)?;
        let hidden = affine(state.clone(), hidden_weight, hidden_bias)?;
        let reset = activation::sigmoid(values.clone().slice([0..batch, 0..size]) + hidden.clone().slice([0..batch, 0..size]));
        let update = activation::sigmoid(
            values.clone().slice([0..batch, size..2 * size]) + hidden.clone().slice([0..batch, size..2 * size]),
        );
        let next =
            activation::tanh(values.slice([0..batch, 2 * size..3 * size]) + reset * hidden.slice([0..batch, 2 * size..3 * size]));
        Ok(update.clone() * state + (1.0 - update) * next)
    }
}

fn affine_parameters(weight: &StoredWeight<2>, bias: &StoredWeight<1>) -> nim_error::Result<(Tensor<2>, Tensor<1>)> {
    let (device, storage_dtype) = match weight {
        StoredWeight::Native(tensor) => (tensor.device(), tensor.dtype()),
        StoredWeight::Packed { data, .. } => (data.device(), DType::BF16),
    };

    checked_operation(&device, storage_dtype, "GRU weight preparation (stored dtype)", || {
        let weight = weight.value()?;
        let bias = bias.value()?;
        let stored = weight.dtype();

        if matches!(stored, DType::F16 | DType::BF16) && is_cpu(&device) {
            static F16: std::sync::Once = std::sync::Once::new();
            static BF16: std::sync::Once = std::sync::Once::new();

            let once = if stored == DType::F16 { &F16 } else { &BF16 };
            once.call_once(|| {
                tracing::warn!(?device, storage_dtype = ?stored, compute_dtype = "F32", operation = "GRU linear", "using CPU precision fallback; weights remain stored at their selected precision");
            });

            Ok((as_f32(weight).swap_dims(0, 1), as_f32(bias)))
        } else if matches!(stored, DType::F16 | DType::BF16) {
            Ok((weight, bias))
        } else {
            Ok((as_f32(weight).swap_dims(0, 1), as_f32(bias)))
        }
    })?
}

fn affine(input: Tensor<2>, weight: Tensor<2>, bias: Tensor<1>) -> nim_error::Result<Tensor<2>> {
    let dtype = weight.dtype();
    let device = input.device();

    checked_operation(&device, dtype, "GRU linear operation (compute dtype)", || {
        if matches!(dtype, DType::F16 | DType::BF16) {
            linear(input, weight, Some(bias))
        } else {
            input.matmul(weight) + bias.unsqueeze_dim::<2>(0)
        }
    })
}
