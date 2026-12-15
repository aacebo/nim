use burn::module::Param;
use burn::nn::{Linear, RmsNorm};
use burn::tensor::{DType, Device, FloatDType, Tensor, TensorData};

use crate::bf16_storage::StoredWeight;
use crate::encoder::{as_f32, linear};
use crate::weights::Weights;

#[derive(Clone, Debug)]
pub struct DecoderLinear {
    layer: LinearLayer,
}

#[derive(Clone, Debug)]
pub struct DecoderNorm {
    norm: Norm,
}

impl DecoderLinear {
    pub fn new(weights: &Weights, name: &str, input: usize, output: usize, bias: bool) -> nim_error::Result<Self> {
        let weight = weights.parameter(&format!("{name}.weight"), [output, input], true)?;
        let bias = if bias {
            Some(weights.parameter(&format!("{name}.bias"), [output], false)?)
        } else {
            None
        };
        Self::from_weight(weight, bias)
    }

    pub fn from_weight(weight: StoredWeight<2>, bias: Option<StoredWeight<1>>) -> nim_error::Result<Self> {
        let layer = if weight.dtype() == DType::F32 && bias.as_ref().is_none_or(|value| value.dtype() == DType::F32) {
            LinearLayer::Native(Linear {
                weight: Param::from_tensor(weight.value()?.swap_dims(0, 1)),
                bias: bias.map(|value| value.value().map(Param::from_tensor)).transpose()?,
            })
        } else {
            LinearLayer::Dynamic { weight, bias }
        };

        Ok(Self { layer })
    }

    pub fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        match &self.layer {
            LinearLayer::Native(layer) => Ok(layer.forward(input.cast(FloatDType::F32))),
            LinearLayer::Dynamic { weight, bias } => Ok(linear(
                input,
                weight.value()?,
                bias.as_ref().map(StoredWeight::value).transpose()?,
            )),
        }
    }
}

impl DecoderNorm {
    pub fn new(weights: &Weights, name: &str, size: usize, epsilon: f64, offset: f64) -> nim_error::Result<Self> {
        let weight = weights.parameter(&format!("{name}.weight"), [size], false)?;
        Ok(Self::from_weight(weight, epsilon, offset))
    }

    pub fn from_weight(weight: StoredWeight<1>, epsilon: f64, offset: f64) -> Self {
        let norm = match weight {
            StoredWeight::Native(weight) if weight.dtype() == DType::F32 => Norm::Native(RmsNorm {
                gamma: Param::from_tensor(as_f32(weight) + offset),
                epsilon,
            }),
            weight => Norm::Dynamic { weight, epsilon, offset },
        };

        Self { norm }
    }

    pub fn forward<const D: usize>(&self, input: Tensor<D>) -> nim_error::Result<Tensor<D>> {
        match &self.norm {
            Norm::Native(norm) => Ok(norm.forward(input)),
            Norm::Dynamic { weight, epsilon, offset } => {
                let norm = RmsNorm {
                    gamma: Param::from_tensor(as_f32(weight.value()?) + *offset),
                    epsilon: *epsilon,
                };

                Ok(norm.forward(input))
            }
        }
    }
}

pub fn rotary(device: &Device, dim: usize, theta: f64, offset: usize, seq: usize) -> (Tensor<4>, Tensor<4>) {
    let half = dim / 2;
    let mut cos = Vec::with_capacity(seq * half);
    let mut sin = Vec::with_capacity(seq * half);

    for position in offset..offset + seq {
        for index in 0..half {
            let angle = position as f32 / theta.powf((2 * index) as f64 / dim as f64) as f32;
            cos.push(angle.cos());
            sin.push(angle.sin());
        }
    }

    (
        Tensor::from_data(TensorData::new(cos, [1, 1, seq, half]), device),
        Tensor::from_data(TensorData::new(sin, [1, 1, seq, half]), device),
    )
}

pub fn rotate(input: Tensor<4>, cos: &Tensor<4>, sin: &Tensor<4>) -> Tensor<4> {
    let [batch, heads, seq, dim] = input.dims();
    let left = input.clone().slice([0..batch, 0..heads, 0..seq, 0..dim / 2]);
    let right = input.slice([0..batch, 0..heads, 0..seq, dim / 2..dim]);
    Tensor::cat(
        vec![
            left.clone() * cos.clone() - right.clone() * sin.clone(),
            right * cos.clone() + left * sin.clone(),
        ],
        3,
    )
}

#[derive(Clone, Debug)]
enum LinearLayer {
    Native(Linear),
    Dynamic {
        weight: StoredWeight<2>,
        bias: Option<StoredWeight<1>>,
    },
}

#[derive(Clone, Debug)]
enum Norm {
    Native(RmsNorm),
    Dynamic {
        weight: StoredWeight<1>,
        epsilon: f64,
        offset: f64,
    },
}
