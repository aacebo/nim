#[cfg(any(feature = "audio", feature = "vision"))]
use burn::backend::{CubeDevice, DispatchDevice};
use burn::tensor::{DType, Device, FloatDType, Tensor, module, quantization::QuantValue};
use burn::{
    module::Param,
    nn::{LayerNorm, LayerNormConfig, Linear},
};

use crate::bf16_storage::StoredWeight;
use crate::weights::Weights;

#[derive(Clone, Debug)]
pub struct EncoderLinear {
    weight: StoredWeight<2>,
    bias: StoredWeight<1>,
}

#[derive(Clone, Debug)]
pub struct EncoderNorm {
    weight: StoredWeight<1>,
    bias: StoredWeight<1>,
    epsilon: f64,
}

impl EncoderLinear {
    pub fn new(weights: &Weights, name: &str, input: usize, output: usize) -> nim_error::Result<Self> {
        Ok(Self {
            weight: weights.parameter(&format!("{name}.weight"), [output, input], true)?,
            bias: weights.parameter(&format!("{name}.bias"), [output], false)?,
        })
    }

    pub fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        Ok(linear(input, self.weight.value()?, Some(self.bias.value()?)))
    }

    pub fn into_module(self) -> nim_error::Result<Linear> {
        if self.weight.dtype() != DType::F32 || self.bias.dtype() != DType::F32 {
            return Err(nim_error::Diagnostic::message("linear module requires FP32 parameters"));
        }

        Ok(Linear {
            weight: Param::from_tensor(self.weight.value()?.swap_dims(0, 1)),
            bias: Some(Param::from_tensor(self.bias.value()?)),
        })
    }
}

impl EncoderNorm {
    pub fn new(weights: &Weights, name: &str, size: usize, epsilon: f64) -> nim_error::Result<Self> {
        Ok(Self {
            weight: weights.parameter(&format!("{name}.weight"), [size], false)?,
            bias: weights.parameter(&format!("{name}.bias"), [size], false)?,
            epsilon,
        })
    }

    pub fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        Ok(module::layer_norm(
            input,
            as_f32(self.weight.value()?),
            Some(as_f32(self.bias.value()?)),
            self.epsilon,
        ))
    }

    pub fn into_module(self, device: &Device) -> nim_error::Result<LayerNorm> {
        if self.weight.dtype() != DType::F32 || self.bias.dtype() != DType::F32 {
            return Err(nim_error::Diagnostic::message(
                "layer normalization module requires FP32 parameters",
            ));
        }

        let mut norm = LayerNormConfig::new(self.weight.dims()[0])
            .with_epsilon(self.epsilon)
            .init(device);
        norm.gamma = Param::from_tensor(self.weight.value()?);
        norm.beta = Some(Param::from_tensor(self.bias.value()?));
        Ok(norm)
    }
}

pub fn as_f32<const D: usize>(tensor: Tensor<D>) -> Tensor<D> {
    let stored = tensor.dtype();

    let once = match stored {
        DType::QFloat(_) => {
            static QUANTIZED: std::sync::Once = std::sync::Once::new();
            Some(&QUANTIZED)
        }
        DType::F16 => {
            static F16: std::sync::Once = std::sync::Once::new();
            Some(&F16)
        }
        DType::BF16 => {
            static BF16: std::sync::Once = std::sync::Once::new();
            Some(&BF16)
        }
        _ => None,
    };

    if let Some(once) = once {
        once.call_once(|| {
            tracing::info!(device = ?tensor.device(), storage_dtype = ?stored, compute_dtype = "F32", "using per-operation precision fallback; weights remain stored at their selected precision");
        });
    }

    tensor.dequantize().cast(FloatDType::F32)
}

#[cfg(any(feature = "audio", feature = "vision"))]
pub fn compute_weight(weight: Tensor<2>) -> (Tensor<2>, FloatDType) {
    let stored = weight.dtype();
    let device = weight.device();

    if matches!(stored, DType::QFloat(_)) {
        static QUANTIZED: std::sync::Once = std::sync::Once::new();
        QUANTIZED.call_once(|| {
            tracing::info!(?device, storage_dtype = ?stored, compute_dtype = "F32", operation = "convolution", "using per-operation precision fallback; weights remain quantized in storage");
        });
    }

    let dtype = match stored {
        DType::F16 | DType::BF16 if is_cpu(&device) => {
            static F16: std::sync::Once = std::sync::Once::new();
            static BF16: std::sync::Once = std::sync::Once::new();

            let once = if stored == DType::F16 { &F16 } else { &BF16 };
            once.call_once(|| {
                tracing::warn!(?device, storage_dtype = ?stored, compute_dtype = "F32", operation = "convolution", "using CPU precision fallback; weights remain stored at their selected precision");
            });
            FloatDType::F32
        }
        DType::F16 => FloatDType::F16,
        DType::BF16 => FloatDType::BF16,
        _ => FloatDType::F32,
    };

    (weight.dequantize().cast(dtype), dtype)
}

#[cfg(any(feature = "audio", feature = "vision"))]
pub fn is_cpu(device: &Device) -> bool {
    matches!(
        device.as_dispatch(),
        DispatchDevice::Cube(CubeDevice::Cpu(_)) | DispatchDevice::Flex(_)
    )
}

#[cfg(any(feature = "audio", feature = "vision"))]
pub fn checked_operation<T>(
    device: &Device,
    dtype: impl std::fmt::Debug,
    operation: &str,
    run: impl FnOnce() -> T,
) -> nim_error::Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).map_err(|error| {
        let message = error
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| error.downcast_ref::<&str>().copied())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let reason = if message.contains("out of memory") || message.contains("out-of-memory") || message.contains("outofmemory")
        {
            "the device ran out of memory"
        } else if message.contains("compilation") || message.contains("compile") || message.contains("compiler") {
            "kernel compilation failed"
        } else if message.contains("resource") || message.contains("shared memory") || message.contains("workgroup") {
            "the kernel exceeded a device resource limit"
        } else if message.contains("shape")
            || message.contains("dimension")
            || message.contains("channel")
            || message.contains("groups")
        {
            "the tensor shape or operation configuration is unsupported"
        } else if message.contains("dtype") || message.contains("element type") || message.contains("unsupported") {
            "the operation or dtype is unsupported"
        } else {
            "the backend panicked; details were omitted"
        };

        nim_error::Diagnostic::message(format!("{operation} failed on {device:?} with {dtype:?}: {reason}"))
    })
}

#[cfg(any(feature = "audio", feature = "vision"))]
pub fn convolution_weight<const D: usize>(
    source: &StoredWeight<2>,
    shape: [usize; D],
    repeats: usize,
    device: &Device,
) -> nim_error::Result<(Tensor<D>, FloatDType)> {
    let rows = *shape
        .first()
        .ok_or_else(|| nim_error::Diagnostic::message("convolution weight has no dimensions"))?;
    let width = shape[1..]
        .iter()
        .try_fold(1usize, |size, dimension| size.checked_mul(*dimension))
        .ok_or_else(|| nim_error::Diagnostic::message("convolution weight shape overflows"))?;
    let expanded = width
        .checked_mul(repeats)
        .ok_or_else(|| nim_error::Diagnostic::message("convolution weight shape overflows"))?;
    let stored = match source {
        StoredWeight::Native(weight) => weight.dtype(),
        StoredWeight::Packed { .. } => DType::BF16,
    };

    checked_operation(device, stored, "convolution weight preparation (stored dtype)", || {
        let (weight, dtype) = compute_weight(source.value()?);
        let weight = weight
            .slice([0..rows, 0..expanded])
            .reshape([rows, width, repeats])
            .slice([0..rows, 0..width, 0..1])
            .reshape(shape);

        Ok((weight, dtype))
    })?
}

pub fn linear<const D: usize>(input: Tensor<D>, weight: Tensor<2>, bias: Option<Tensor<1>>) -> Tensor<D> {
    let device = input.device();
    let weight = match weight.dtype() {
        DType::QFloat(scheme) if scheme.value == QuantValue::Q4S && device != Device::cpu() && device != Device::flex() => {
            static QUANTIZED: std::sync::Once = std::sync::Once::new();
            QUANTIZED.call_once(|| {
                tracing::info!(?device, storage_dtype = ?scheme, compute_dtype = "F32", operation = "linear", "using per-operation precision fallback; weights remain quantized in storage");
            });
            weight.dequantize()
        }
        _ => weight,
    };

    let dtype = match weight.dtype() {
        DType::QFloat(_) => FloatDType::F32,
        dtype => FloatDType::from(dtype),
    };

    module::linear(input.cast(dtype), weight.swap_dims(0, 1), bias.map(|bias| bias.cast(dtype))).cast(FloatDType::F32)
}
