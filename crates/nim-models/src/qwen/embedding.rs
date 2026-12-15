use burn::backend::{BackendTensor, BackendTypes, Cpu, DispatchKindConversion, DispatchTensor, Flex, ops::FloatTensorOps};
use burn::cubecl::{self as cubecl, prelude::*, quant::scheme::QuantStore};
use burn::tensor::{
    DType, Device, FloatDType, Int, IntDType, Shape, Tensor, TensorData, module,
    quantization::{QuantMode, QuantValue, ScaleDtype},
};

use crate::bf16_storage::StoredWeight;
use crate::encoder::as_f32;

#[derive(Clone, Debug)]
pub struct Table {
    inner: TableKind,
}

#[derive(Clone, Debug)]
enum TableKind {
    Float(StoredWeight<2>),
    Cube {
        device: Device,
        values: <Cpu as BackendTypes>::QuantizedTensorPrimitive,
        scales: <Cpu as BackendTypes>::QuantizedTensorPrimitive,
        width: usize,
        block: usize,
        bits: usize,
    },
    Flex {
        tensor: <Flex as BackendTypes>::QuantizedTensorPrimitive,
        rows: usize,
        width: usize,
        block: usize,
    },
}

impl Table {
    pub fn new(weight: StoredWeight<2>) -> nim_error::Result<Self> {
        if !matches!(weight.dtype(), DType::QFloat(_)) {
            return Ok(Self {
                inner: TableKind::Float(weight),
            });
        }

        let weight = weight.value()?;
        let [rows, width] = weight.dims();
        let device = weight.device();
        let DType::QFloat(scheme) = weight.dtype() else {
            return Err(nim_error::Diagnostic::message("embedding weight is not quantized"));
        };
        let bits = match scheme.value {
            QuantValue::Q4S => 4,
            QuantValue::Q8S => 8,
            _ => return Err(nim_error::Diagnostic::message("unsupported quantized embedding value type")),
        };
        let block = scheme.block_size().map(|size| size.num_elements()).unwrap_or(0);

        if rows > i32::MAX as usize
            || width == 0
            || width > u32::MAX as usize
            || rows.checked_mul(width).is_none_or(|size| size > u32::MAX as usize)
            || scheme.mode != QuantMode::Symmetric
            || scheme.num_levels() != 1
            || scheme.scale_dtype() != ScaleDtype::F32
            || scheme
                .block_size()
                .is_none_or(|size| size.as_slice().len() > 2 || size.as_dim::<2>() != [1, block as u8])
            || !(if bits == 4 {
                block == 8
            } else {
                matches!(block, 4 | 8 | 16 | 32)
            })
            || !width.is_multiple_of(block)
            || !width.is_multiple_of(32 / bits)
        {
            return Err(nim_error::Diagnostic::message(format!(
                "unsupported quantized embedding layout: {scheme:?}"
            )));
        }

        let inner = if device == Device::flex() {
            if scheme.store != QuantStore::Native {
                return Err(nim_error::Diagnostic::message("unsupported Flex quantized embedding storage"));
            }

            let tensor = <DispatchTensor as DispatchKindConversion<Flex>>::try_into_backend(weight.into_dispatch())
                .map_err(nim_error::Diagnostic::message)?;
            let BackendTensor::Quantized(tensor) = tensor else {
                return Err(nim_error::Diagnostic::message("unsupported Flex quantized embedding backend"));
            };
            let values = tensor
                .tensor()
                .as_slice::<i8>()
                .ok_or_else(|| nim_error::Diagnostic::message("Flex embedding weights must be contiguous"))?;
            let value_count = rows.checked_mul(width);
            let scale_count = rows.checked_mul(width / block);

            if value_count.is_none_or(|count| count > values.len())
                || scale_count.is_none_or(|count| count > tensor.scales().len())
            {
                return Err(nim_error::Diagnostic::message("invalid Flex quantized embedding storage"));
            }

            TableKind::Flex {
                tensor,
                rows,
                width,
                block,
            }
        } else {
            if scheme.store != QuantStore::PackedU32(0) {
                return Err(nim_error::Diagnostic::message("unsupported quantized embedding storage"));
            }

            let tensor = <DispatchTensor as DispatchKindConversion<Cpu>>::try_into_backend(weight.into_dispatch())
                .map_err(nim_error::Diagnostic::message)?;
            let BackendTensor::Quantized(tensor) = tensor else {
                return Err(nim_error::Diagnostic::message("unsupported quantized embedding backend"));
            };

            if tensor.meta.is_tiled() {
                return Err(nim_error::Diagnostic::message("quantized embedding weights must be untiled"));
            }

            let (values, scales) = tensor
                .quantized_handles()
                .ok_or_else(|| nim_error::Diagnostic::message("quantized embedding scales are missing"))?;
            let value_bytes = rows.checked_mul(width / (32 / bits)).and_then(|size| size.checked_mul(4));
            let scale_bytes = rows.checked_mul(width / block).and_then(|size| size.checked_mul(4));

            if values.meta.is_tiled()
                || !values.is_contiguous()
                || scales.dtype != DType::F32
                || scales.meta.is_tiled()
                || !scales.is_contiguous()
                || value_bytes.is_none_or(|size| size as u64 > values.handle.size())
                || scale_bytes.is_none_or(|size| size as u64 > scales.handle.size())
            {
                return Err(nim_error::Diagnostic::message(
                    "unsupported quantized embedding storage or scales",
                ));
            }

            TableKind::Cube {
                device,
                values,
                scales,
                width,
                block,
                bits,
            }
        };

        Ok(Self { inner })
    }

    pub fn forward(&self, ids: Tensor<2, Int>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq] = ids.dims();

        match &self.inner {
            TableKind::Float(weight) => Ok(module::embedding(as_f32(weight.value()?), ids)),
            TableKind::Cube {
                device,
                values,
                scales,
                width,
                block,
                bits,
            } => {
                if ids.device() != *device {
                    return Err(nim_error::Diagnostic::message("embedding indices are on a different device"));
                }

                let elements = batch
                    .checked_mul(seq)
                    .and_then(|size| size.checked_mul(*width))
                    .filter(|size| *size <= u32::MAX as usize)
                    .ok_or_else(|| nim_error::Diagnostic::message("embedding output exceeds supported indexing"))?;
                let ids = ids
                    .cast(IntDType::I32)
                    .try_into_primitive::<Cpu>()
                    .map_err(|error| nim_error::Diagnostic::message(format!("invalid embedding indices: {error:?}")))?;

                if ids.device != values.device || ids.meta.is_tiled() || !ids.is_contiguous() {
                    return Err(nim_error::Diagnostic::message(
                        "embedding indices must be contiguous on the weight device",
                    ));
                }

                let output = Cpu::float_empty(Shape::new([batch, seq, *width]), &values.device, FloatDType::F32);

                if elements != 0 {
                    let client = values.client.clone();
                    let cube_dim = CubeDim::new(&client, elements);
                    let cube_count = cubecl::calculate_cube_count_elemwise(&client, elements, cube_dim);
                    lookup_kernel::launch(
                        &client,
                        cube_count,
                        cube_dim,
                        values.clone().into_buffer_arg(),
                        scales.clone().into_buffer_arg(),
                        ids.into_buffer_arg(),
                        output.clone().into_buffer_arg(),
                        *width as u32,
                        *block as u32,
                        *bits as u32,
                    );
                }

                Ok(Tensor::<3>::from_primitive::<Cpu>(output))
            }
            TableKind::Flex {
                tensor,
                rows,
                width,
                block,
            } => {
                if ids.device() != Device::flex() {
                    return Err(nim_error::Diagnostic::message("embedding indices are on a different device"));
                }

                let values = tensor
                    .tensor()
                    .as_slice::<i8>()
                    .ok_or_else(|| nim_error::Diagnostic::message("Flex embedding weights must be contiguous"))?;
                let scales = tensor.scales();
                let ids = ids
                    .try_into_data()
                    .map_err(nim_error::Diagnostic::message)?
                    .try_to_vec_as::<i64>()
                    .map_err(nim_error::Diagnostic::message)?;
                let length = batch
                    .checked_mul(seq)
                    .and_then(|size| size.checked_mul(*width))
                    .ok_or_else(|| nim_error::Diagnostic::message("embedding output shape overflows"))?;
                let mut output = Vec::with_capacity(length);

                for id in ids {
                    let row = usize::try_from(id).map_err(nim_error::Diagnostic::from)?;

                    if row >= *rows {
                        return Err(nim_error::Diagnostic::message("embedding token is outside the vocabulary"));
                    }

                    for column in 0..*width {
                        output.push(f32::from(values[row * *width + column]) * scales[row * (*width / *block) + column / *block]);
                    }
                }

                Ok(Tensor::from_data(
                    TensorData::new(output, [batch, seq, *width]),
                    &Device::flex(),
                ))
            }
        }
    }
}

#[cube(launch)]
fn lookup_kernel(values: &[u32], scales: &[f32], ids: &[i32], output: &mut [f32], width: u32, block: u32, bits: u32) {
    if ABSOLUTE_POS >= output.len() {
        terminate!();
    }

    let column = u32::cast_from(ABSOLUTE_POS) % width;
    let row = u32::cast_from(ids[ABSOLUTE_POS / usize::cast_from(width)]);
    let per_word = 32 / bits;
    let word = values[usize::cast_from(row * (width / per_word) + column / per_word)];
    let raw = (word >> ((column % per_word) * bits)) & ((1u32 << bits) - 1);
    let sign = 1u32 << (bits - 1);
    let value = i32::cast_from(raw ^ sign) - i32::cast_from(sign);
    output[ABSOLUTE_POS] = f32::cast_from(value) * scales[usize::cast_from(row * (width / block) + column / block)];
}
