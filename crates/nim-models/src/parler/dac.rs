use burn::tensor::{
    Device, Int, Tensor, TensorData, module,
    ops::{ConvOptions, ConvTransposeOptions},
};

use crate::bf16_storage::StoredWeight;
use crate::encoder::{as_f32, checked_operation, convolution_weight};
use crate::weights::Weights;

use super::config::DacConfig;

pub struct Dac {
    device: Device,
    codebooks: Vec<Codebook>,
    first: Conv,
    blocks: Vec<Block>,
    final_snake: Snake,
    final_conv: Conv,
}

struct Codebook {
    embeddings: StoredWeight<2>,
    projection: Conv,
}

struct Conv {
    weight: StoredWeight<2>,
    bias: StoredWeight<1>,
    shape: [usize; 3],
    repeats: usize,
    stride: usize,
    padding: usize,
    dilation: usize,
    transpose: bool,
}

struct Snake {
    alpha: StoredWeight<3>,
}

struct Residual {
    first_snake: Snake,
    first: Conv,
    second_snake: Snake,
    second: Conv,
}

struct Block {
    snake: Snake,
    conv: Conv,
    residuals: Vec<Residual>,
}

impl Dac {
    pub fn new(weights: &Weights, config: &DacConfig, device: Device) -> nim_error::Result<Self> {
        if config.num_codebooks == 0 {
            return Err(nim_error::Diagnostic::message("DAC requires at least one codebook"));
        }

        let mut codebooks = Vec::new();

        for index in 0..config.num_codebooks {
            let name = format!("audio_encoder.quantizer.quantizers.{index}");
            codebooks.push(Codebook {
                embeddings: weights.parameter(&format!("{name}.codebook.weight"), [config.codebook_size, 8], true)?,
                projection: Conv::new(
                    weights,
                    &format!("{name}.out_proj"),
                    [config.latent_dim, 8, 1],
                    1,
                    0,
                    1,
                    false,
                )?,
            });
        }

        let mut blocks = Vec::new();
        let mut channels = 1536;

        for (index, stride) in [8, 8, 4, 2].into_iter().enumerate() {
            let name = format!("audio_encoder.decoder.block.{index}");
            let output = channels / 2;
            let mut residuals = Vec::new();

            for (unit, dilation) in [1, 3, 9].into_iter().enumerate() {
                residuals.push(Residual::new(
                    weights,
                    &format!("{name}.res_unit{}", unit + 1),
                    output,
                    dilation,
                )?);
            }

            blocks.push(Block {
                snake: Snake::new(weights, &format!("{name}.snake1"), channels)?,
                conv: Conv::new(
                    weights,
                    &format!("{name}.conv_t1"),
                    [channels, output, stride * 2],
                    stride,
                    stride.div_ceil(2),
                    1,
                    true,
                )?,
                residuals,
            });
            channels = output;
        }

        Ok(Self {
            device,
            codebooks,
            first: Conv::new(
                weights,
                "audio_encoder.decoder.conv1",
                [1536, config.latent_dim, 7],
                1,
                3,
                1,
                false,
            )?,
            blocks,
            final_snake: Snake::new(weights, "audio_encoder.decoder.snake1", channels)?,
            final_conv: Conv::new(weights, "audio_encoder.decoder.conv2", [1, channels, 7], 1, 3, 1, false)?,
        })
    }

    pub fn decode(&self, codes: &[Vec<u32>]) -> nim_error::Result<Vec<f32>> {
        if codes.len() != self.codebooks.len()
            || codes.is_empty()
            || codes[0].is_empty()
            || codes.iter().any(|row| row.len() != codes[0].len())
        {
            return Err(nim_error::Diagnostic::message("invalid DAC codebooks"));
        }

        let frames = codes[0].len();
        let mut sum = None;

        for (codebook, codes) in self.codebooks.iter().zip(codes) {
            if codes.iter().any(|id| *id as usize >= codebook.embeddings.dims()[0]) {
                return Err(nim_error::Diagnostic::message("DAC code is out of range"));
            }

            let ids = Tensor::<2, Int>::from_data(
                TensorData::new(codes.iter().map(|id| *id as i64).collect(), [1, frames]),
                &self.device,
            );
            let values = module::embedding(as_f32(codebook.embeddings.value()?), ids).swap_dims(1, 2);
            let values = codebook.projection.forward(values)?;
            sum = Some(match sum {
                Some(sum) => sum + values,
                None => values,
            });
        }

        let sum = sum.ok_or_else(|| nim_error::Diagnostic::message("DAC codebooks are empty"))?;
        let mut output = self.first.forward(sum)?;

        for block in &self.blocks {
            output = block.conv.forward(block.snake.forward(output)?)?;

            for residual in &block.residuals {
                output = residual.forward(output)?;
            }
        }

        let output = self.final_conv.forward(self.final_snake.forward(output)?)?;
        output
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)
    }
}

impl Conv {
    fn new(
        weights: &Weights,
        name: &str,
        shape: [usize; 3],
        stride: usize,
        padding: usize,
        dilation: usize,
        transpose: bool,
    ) -> nim_error::Result<Self> {
        let (weight, repeats) = weights.convolution_weight(&format!("{name}.weight"), shape)?;
        let output = if transpose { shape[1] } else { shape[0] };
        Ok(Self {
            weight,
            bias: weights.parameter(&format!("{name}.bias"), [output], false)?,
            shape,
            repeats,
            stride,
            padding,
            dilation,
            transpose,
        })
    }

    fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let device = input.device();
        let (weight, dtype) = convolution_weight(&self.weight, self.shape, self.repeats, &device)?;
        let bias = self.bias.value()?;
        let operation = if self.transpose {
            "transposed 1D convolution (compute dtype)"
        } else {
            "1D convolution (compute dtype)"
        };

        checked_operation(&device, dtype, operation, || {
            let bias = Some(bias.dequantize().cast(dtype));
            let input = input.cast(dtype);

            as_f32(if self.transpose {
                module::conv_transpose1d(
                    input,
                    weight,
                    bias,
                    ConvTransposeOptions::new([self.stride], [self.padding], [0], [self.dilation], 1),
                )
            } else {
                module::conv1d(
                    input,
                    weight,
                    bias,
                    ConvOptions::new([self.stride], [self.padding], [self.dilation], 1),
                )
            })
        })
    }
}

impl Snake {
    fn new(weights: &Weights, name: &str, channels: usize) -> nim_error::Result<Self> {
        Ok(Self {
            alpha: weights.parameter(&format!("{name}.alpha"), [1, channels, 1], false)?,
        })
    }

    fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let alpha = as_f32(self.alpha.value()?);
        let sin = (alpha.clone() * input.clone()).sin();
        Ok(input + sin.square() / (alpha + 1e-9))
    }
}

impl Residual {
    fn new(weights: &Weights, name: &str, channels: usize, dilation: usize) -> nim_error::Result<Self> {
        Ok(Self {
            first_snake: Snake::new(weights, &format!("{name}.snake1"), channels)?,
            first: Conv::new(
                weights,
                &format!("{name}.conv1"),
                [channels, channels, 7],
                1,
                3 * dilation,
                dilation,
                false,
            )?,
            second_snake: Snake::new(weights, &format!("{name}.snake2"), channels)?,
            second: Conv::new(weights, &format!("{name}.conv2"), [channels, channels, 1], 1, 0, 1, false)?,
        })
    }

    fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let output = self.first.forward(self.first_snake.forward(input.clone())?)?;
        let output = self.second.forward(self.second_snake.forward(output)?)?;
        Ok(output + input)
    }
}
