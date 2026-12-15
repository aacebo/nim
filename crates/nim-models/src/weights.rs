use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use burn::store::{BurnpackStore as PackedStore, ModuleStore, PytorchStore, SafetensorsStore, bridge, burn_pack};
use burn::tensor::{
    DType, Device, FloatDType, Tensor,
    ops::PadMode,
    quantization::{QuantScheme, QuantValue, ScaleDtype},
};
use nim_ai::{Asset, AssetData, Repository};
use sha2::{Digest, Sha256};

const MEL_FILTER: &str = "melspec_extractor.mel_scale.fb";
const DEFAULT_MAPPING: &str = "nim-weight-layout-v9";
const AUDIO_MAPPING: &str = "nim-weight-layout-v10-mel";

pub struct Weights {
    tensors: BTreeMap<String, burn_pack::Tensor>,
    device: Device,
    precision: Option<DType>,
    cache: Option<(PathBuf, std::fs::Metadata)>,
    packed: std::sync::Mutex<BTreeMap<String, (Device, Vec<usize>, Tensor<1, burn::tensor::Int>)>>,
}

impl Weights {
    pub async fn load(repo: &dyn Repository, device: Device, precision: Option<DType>) -> nim_error::Result<Self> {
        let available = match repo.read(Path::new("")).await {
            Ok(AssetData::Directory(entries)) => Some(
                entries
                    .into_iter()
                    .filter_map(|entry| match entry {
                        Asset::File(file) => Some(file.path().to_path_buf()),
                        Asset::Directory(_) => None,
                    })
                    .collect::<BTreeSet<_>>(),
            ),
            _ => None,
        };

        let paths = if contains_file(repo, &available, "model.bpk").await {
            vec![(crate::files::resolve(repo, "model.bpk").await?, WeightFormat::Packed)]
        } else if contains_file(repo, &available, "model.safetensors.index.json").await {
            shards(repo, "model.safetensors.index.json", WeightFormat::SafeTensors).await?
        } else if contains_file(repo, &available, "model.safetensors").await {
            vec![(
                crate::files::resolve(repo, "model.safetensors").await?,
                WeightFormat::SafeTensors,
            )]
        } else if contains_file(repo, &available, "pytorch_model.bin.index.json").await {
            shards(repo, "pytorch_model.bin.index.json", WeightFormat::PyTorch).await?
        } else {
            vec![(crate::files::resolve(repo, "pytorch_model.bin").await?, WeightFormat::PyTorch)]
        };

        let identity = if quant_value(precision).is_some() {
            source_identity(repo, &paths).await
        } else {
            None
        };

        Self::from_sources_cached(paths, identity, device, precision).await
    }

    pub async fn load_safetensors(
        repo: &dyn Repository,
        name: &str,
        device: Device,
        precision: Option<DType>,
    ) -> nim_error::Result<Self> {
        let path = crate::files::resolve(repo, name).await?;
        let paths = vec![(path, WeightFormat::SafeTensors)];
        let identity = if quant_value(precision).is_some() {
            source_identity(repo, &paths).await
        } else {
            None
        };

        Self::from_sources_cached(paths, identity, device, precision).await
    }

    fn from_paths(paths: &[PathBuf], device: Device, precision: Option<DType>) -> nim_error::Result<Self> {
        let sources = paths
            .iter()
            .map(|path| {
                let extension = path.extension().and_then(|value| value.to_str()).unwrap_or_default();
                let format = match extension {
                    "safetensors" => WeightFormat::SafeTensors,
                    "bin" | "pt" | "pth" => WeightFormat::PyTorch,
                    "bpk" => WeightFormat::Packed,
                    _ => {
                        return Err(nim_error::Diagnostic::message(format!(
                            "unsupported weight file: {}",
                            path.display()
                        )));
                    }
                };

                Ok((path.clone(), format))
            })
            .collect::<nim_error::Result<Vec<_>>>()?;

        Self::from_sources(&sources, device, precision)
    }

    pub fn contains(&self, name: &str) -> bool {
        self.tensors.contains_key(name)
    }

    pub fn shape(&self, name: &str) -> Option<&[usize]> {
        self.tensors.get(name).map(|tensor| tensor.shape.as_slice())
    }

    pub fn is_f32_prefix(&self, prefix: &str) -> bool {
        if !matches!(self.precision, None | Some(DType::F32)) {
            return false;
        }

        let mut tensors = self.tensors.iter().filter(|(name, _)| name.starts_with(prefix)).peekable();
        tensors.peek().is_some() && tensors.all(|(_, tensor)| tensor.dtype == DType::F32)
    }

    pub fn contains_dtype(&self, dtype: DType) -> bool {
        self.tensors.values().any(|tensor| tensor.dtype == dtype)
    }

    pub fn is_quantized(&self) -> bool {
        self.tensors.values().any(|tensor| matches!(tensor.dtype, DType::QFloat(_)))
    }

    pub fn device(mut self, device: Device) -> Self {
        if self.device != device {
            self.packed = std::sync::Mutex::new(BTreeMap::new());
        }

        self.device = device;
        self
    }

    pub fn parameter<const D: usize>(
        &self,
        name: &str,
        shape: [usize; D],
        quantize: bool,
    ) -> nim_error::Result<crate::bf16_storage::StoredWeight<D>> {
        let tensor = self
            .tensors
            .get(name)
            .ok_or_else(|| nim_error::Diagnostic::message(format!("missing weight tensor `{name}`")))?;
        let target = self.precision.unwrap_or(tensor.dtype);

        if target != DType::BF16 || supports_weight_storage(&self.device, target) {
            return Ok(crate::bf16_storage::StoredWeight::Native(self.tensor(name, shape, quantize)?));
        }

        if tensor.shape.as_slice() != shape {
            return Err(nim_error::Diagnostic::message(format!(
                "weight tensor `{name}` has an invalid shape"
            )));
        }

        if !self.device.supports_dtype(DType::I32) || !self.device.supports_dtype(DType::F32) {
            return Err(nim_error::Diagnostic::message(format!(
                "device cannot unpack BF16 weight tensor `{name}`: I32 and F32 storage are required"
            )));
        }

        static BF16_FALLBACK: std::sync::Once = std::sync::Once::new();

        BF16_FALLBACK.call_once(|| {
            tracing::warn!(device = ?self.device, "native BF16 storage is unavailable; weights remain packed as BF16 and operations widen them individually to F32");
        });

        let elements = shape
            .iter()
            .try_fold(1usize, |total, dimension| total.checked_mul(*dimension))
            .ok_or_else(|| nim_error::Diagnostic::message(format!("weight tensor `{name}` shape overflows")))?;
        let mut packed = self
            .packed
            .lock()
            .map_err(|error| nim_error::Diagnostic::message(format!("packed weight cache lock failed: {error}")))?;

        if let Some((device, stored_shape, data)) = packed.get(name)
            && *device == self.device
            && stored_shape.as_slice() == shape
        {
            if let Some((path, expected)) = &self.cache
                && !same_file_state(expected, &std::fs::metadata(path)?)?
            {
                return Err(nim_error::Diagnostic::message(format!(
                    "model cache changed before reading {}",
                    path.display()
                )));
            }

            return Ok(crate::bf16_storage::StoredWeight::Packed {
                data: data.clone(),
                shape,
            });
        }

        let mut data = self.tensor_data(tensor)?;

        if let DType::QFloat(scheme) = data.dtype() {
            if !supports_weight_storage(&Device::cpu(), DType::QFloat(scheme)) {
                return Err(nim_error::Diagnostic::message(format!(
                    "CPU cannot dequantize {scheme:?} for weight tensor `{name}`"
                )));
            }

            data = Tensor::<D>::from_data(data, (&Device::cpu(), DType::QFloat(scheme)))
                .dequantize()
                .try_into_data()
                .map_err(nim_error::Diagnostic::message)?;
        }

        let values = data
            .try_to_vec_as::<burn::tensor::bf16>()
            .map_err(nim_error::Diagnostic::message)?;

        if values.len() != elements {
            return Err(nim_error::Diagnostic::message(format!(
                "weight tensor `{name}` has an invalid element count"
            )));
        }

        let words = values
            .chunks(2)
            .map(|pair| {
                let first = u32::from(pair[0].to_bits());
                let second = pair.get(1).map_or(0, |value| u32::from(value.to_bits()));
                (first | second << 16) as i32
            })
            .collect::<Vec<_>>();
        let count = words.len();
        let data =
            Tensor::<1, burn::tensor::Int>::from_data(burn::tensor::TensorData::new(words, [count]), (&self.device, DType::I32));
        data.clone()
            .try_into_primitive::<burn::backend::Cpu>()
            .map_err(|error| nim_error::Diagnostic::message(format!("device cannot unpack BF16 weight `{name}`: {error:?}")))?;

        packed.insert(name.to_string(), (self.device.clone(), shape.to_vec(), data.clone()));

        Ok(crate::bf16_storage::StoredWeight::Packed { data, shape })
    }

    pub fn tensor<const D: usize>(&self, name: &str, shape: [usize; D], quantize: bool) -> nim_error::Result<Tensor<D>> {
        let tensor = self
            .tensors
            .get(name)
            .ok_or_else(|| nim_error::Diagnostic::message(format!("missing weight tensor `{name}`")))?;

        if tensor.shape.as_slice() != shape {
            return Err(nim_error::Diagnostic::message(format!(
                "weight tensor `{name}` has shape {:?}, expected {shape:?}",
                tensor.shape
            )));
        }

        let dtype = match self.precision {
            None => tensor.dtype,
            Some(DType::QFloat(_)) => DType::F32,
            Some(dtype) => dtype,
        };

        if !matches!(dtype, DType::F16 | DType::BF16 | DType::F32 | DType::F64 | DType::QFloat(_)) {
            return Err(nim_error::Diagnostic::message(format!(
                "weight tensor `{name}` has unsupported dtype {dtype:?}"
            )));
        }

        let source_dtype = match tensor.dtype {
            DType::QFloat(_) => tensor.dtype,
            _ => dtype,
        };

        if !supports_weight_storage(&self.device, dtype) {
            return Err(nim_error::Diagnostic::message(format!(
                "device does not support {dtype:?} for weight tensor `{name}`"
            )));
        }

        let data = self.tensor_data(tensor)?;

        if !supports_weight_storage(&self.device, source_dtype) {
            if matches!(source_dtype, DType::QFloat(_)) && matches!(self.precision, Some(DType::F16 | DType::BF16 | DType::F32)) {
                if !supports_weight_storage(&Device::cpu(), source_dtype) {
                    return Err(nim_error::Diagnostic::message(format!(
                        "neither the selected device nor CPU supports {source_dtype:?} for weight tensor `{name}`"
                    )));
                }

                let data = Tensor::<D>::from_data(data, (&Device::cpu(), source_dtype))
                    .dequantize()
                    .cast(FloatDType::F32)
                    .try_into_data()
                    .map_err(nim_error::Diagnostic::message)?;
                return Ok(Tensor::<D>::from_data(data, (&self.device, dtype)));
            }

            return Err(nim_error::Diagnostic::message(format!(
                "device does not support {source_dtype:?} for weight tensor `{name}`"
            )));
        }

        let mut output = Tensor::<D>::from_data(data, (&self.device, source_dtype));

        if let DType::QFloat(existing) = source_dtype {
            let requested = quant_value(self.precision);

            if self.precision.is_none() || quantize && requested == Some(existing.value) {
                return Ok(output);
            }

            output = output.dequantize().cast(FloatDType::from(dtype));
        }

        if !quantize {
            return Ok(output);
        }

        let Some(value) = quant_value(self.precision) else {
            return Ok(output);
        };

        if preserve_matrix(name, &shape, value) {
            return Ok(output);
        }

        let scheme = quantization_scheme(&shape, value, name)?;

        Ok(output.cast(FloatDType::F32).quantize_dynamic(&scheme))
    }

    #[cfg(any(feature = "audio", feature = "vision"))]
    pub fn convolution_weight<const D: usize>(
        &self,
        name: &str,
        shape: [usize; D],
    ) -> nim_error::Result<(crate::bf16_storage::StoredWeight<2>, usize)> {
        let source = self
            .tensors
            .get(name)
            .ok_or_else(|| nim_error::Diagnostic::message(format!("missing weight tensor `{name}`")))?;
        let target = self.precision.unwrap_or(source.dtype);

        if target == DType::BF16 && !supports_weight_storage(&self.device, target) {
            let Some(&rows) = shape.first() else {
                return Err(nim_error::Diagnostic::message(format!(
                    "weight tensor `{name}` has no dimensions"
                )));
            };

            let width = shape[1..]
                .iter()
                .try_fold(1usize, |total, dimension| total.checked_mul(*dimension))
                .ok_or_else(|| nim_error::Diagnostic::message(format!("weight tensor `{name}` shape overflows")))?;

            if let DType::QFloat(scheme) = source.dtype {
                let channels = *shape
                    .get(1)
                    .ok_or_else(|| nim_error::Diagnostic::message(format!("weight tensor `{name}` has too few dimensions")))?;
                let layout = self
                    .tensors
                    .get(&format!("__nim_layout.{name}"))
                    .map(|tensor| {
                        let values = self
                            .tensor_data(tensor)?
                            .try_to_vec::<i32>()
                            .map_err(nim_error::Diagnostic::message)?;
                        match values.as_slice() {
                            [4] => Ok(QuantValue::Q4S),
                            [8] => Ok(QuantValue::Q8S),
                            _ => Err(nim_error::Diagnostic::message(format!(
                                "invalid quantized layout for `{name}`"
                            ))),
                        }
                    })
                    .transpose()?
                    .unwrap_or(scheme.value);
                let repeats = convolution_repeats(layout, channels);
                let padded = width
                    .checked_mul(repeats)
                    .and_then(|width| width.checked_add(7))
                    .map(|width| width / 8 * 8)
                    .ok_or_else(|| nim_error::Diagnostic::message(format!("weight tensor `{name}` shape overflows")))?;

                if source.shape.as_slice() == [rows, padded] {
                    return Ok((self.parameter(name, [rows, padded], false)?, repeats));
                }
            }

            let value = self.parameter(name, shape, false)?.reshape([rows, width])?;
            return Ok((value, 1));
        }

        let (value, repeats) = self.convolution(name, shape)?;
        Ok((crate::bf16_storage::StoredWeight::Native(value), repeats))
    }

    #[cfg(any(feature = "audio", feature = "vision"))]
    pub fn convolution<const D: usize>(&self, name: &str, shape: [usize; D]) -> nim_error::Result<(Tensor<2>, usize)> {
        let source = self
            .tensors
            .get(name)
            .ok_or_else(|| nim_error::Diagnostic::message(format!("missing weight tensor `{name}`")))?;
        let width = shape[1..].iter().product::<usize>();

        if let DType::QFloat(scheme) = source.dtype {
            let layout = self
                .tensors
                .get(&format!("__nim_layout.{name}"))
                .map(|tensor| {
                    let values = self
                        .tensor_data(tensor)?
                        .try_to_vec::<i32>()
                        .map_err(nim_error::Diagnostic::message)?;

                    match values.as_slice() {
                        [4] => Ok(QuantValue::Q4S),
                        [8] => Ok(QuantValue::Q8S),
                        _ => Err(nim_error::Diagnostic::message(format!(
                            "invalid quantized layout for `{name}`"
                        ))),
                    }
                })
                .transpose()?
                .unwrap_or(scheme.value);
            let repeats = convolution_repeats(layout, shape[1]);
            let padded = (width * repeats).next_multiple_of(8);

            if source.shape.as_slice() == [shape[0], padded] {
                return Ok((self.tensor(name, [shape[0], padded], true)?, repeats));
            }
        }

        let mut tensor = self.tensor(name, shape, false)?.reshape([shape[0], width]);
        let Some(value) = quant_value(self.precision) else {
            return Ok((tensor, 1));
        };

        let repeats = convolution_repeats(value, shape[1]);
        let expanded = width * repeats;
        let padded = expanded.next_multiple_of(8);

        if repeats != 1 {
            tensor = tensor
                .reshape([shape[0], width, 1])
                .repeat_dim(2, repeats)
                .reshape([shape[0], expanded]);
        }

        if padded != expanded {
            tensor = tensor.pad([(0, padded - expanded)], PadMode::Constant(0.0));
        }

        let scheme = quantization_scheme(&[shape[0], padded], value, name)?;
        Ok((tensor.cast(FloatDType::F32).quantize_dynamic(&scheme), repeats))
    }

    fn write_quantized(&self, path: &Path) -> nim_error::Result<()> {
        let value = quant_value(self.precision)
            .ok_or_else(|| nim_error::Diagnostic::message("quantized cache requires INT4 or INT8 precision"))?;
        let mut tensors = Vec::with_capacity(self.tensors.len());

        for tensor in self.tensors.values() {
            let dtype = tensor.dtype;
            let shape = tensor.shape.clone();

            if preserve_matrix(&tensor.name, &shape, value) {
                tensors.push(tensor.clone());
                continue;
            }

            if let DType::QFloat(existing) = dtype {
                if existing.value == value {
                    tensors.push(tensor.clone());
                    continue;
                }

                let scheme = quantization_scheme(&shape, value, &tensor.name)?;
                let source = tensor.clone();
                let device = self.device.clone();
                let target_dtype = DType::QFloat(scheme);
                let length = bridge::data_len(target_dtype, &shape);
                let layout_name = format!("__nim_layout.{}", tensor.name);

                if shape.len() == 2 && !self.contains(&layout_name) {
                    let layout = match existing.value {
                        QuantValue::Q4S => 4,
                        QuantValue::Q8S => 8,
                        other => {
                            return Err(nim_error::Diagnostic::message(format!(
                                "unsupported quantized layout {other:?} for `{}`",
                                tensor.name
                            )));
                        }
                    };

                    tensors.push(bridge::from_data(
                        burn::tensor::TensorData::new(vec![layout], [1]),
                        layout_name,
                        None,
                    ));
                }

                tensors.push(burn_pack::Tensor::deferred(
                    tensor.name.clone(),
                    target_dtype,
                    shape,
                    tensor.param_id,
                    length,
                    move || {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let data = bridge::to_data(&source)?;

                            match source.shape.len() {
                                1 => requantize_data::<1>(data, &device, scheme),
                                2 => requantize_data::<2>(data, &device, scheme),
                                3 => requantize_data::<3>(data, &device, scheme),
                                4 => requantize_data::<4>(data, &device, scheme),
                                5 => requantize_data::<5>(data, &device, scheme),
                                6 => requantize_data::<6>(data, &device, scheme),
                                _ => Err(burn_pack::Error::ValidationError("unsupported quantized tensor rank".into())),
                            }
                        }));
                        result.unwrap_or_else(|_| {
                            Err(burn_pack::Error::ValidationError(format!(
                                "requantization failed for {}",
                                source.name
                            )))
                        })
                    },
                ));
                continue;
            }

            if shape.len() < 2
                || tensor.name.ends_with("bias")
                || tensor.name.ends_with(".alpha")
                || !matches!(dtype, DType::F16 | DType::BF16 | DType::F32 | DType::F64)
            {
                tensors.push(tensor.clone());
                continue;
            }

            if shape.len() > 6 {
                return Err(nim_error::Diagnostic::message(format!(
                    "weight tensor `{}` cannot use {value:?}: unsupported shape {shape:?}",
                    tensor.name
                )));
            }

            if tensor.name == "decoder.lm_heads.weight" && shape.len() == 2 {
                let codebooks = (0..)
                    .take_while(|index| self.contains(&format!("decoder.model.decoder.embed_tokens.{index}.weight")))
                    .count();

                if codebooks > 0 {
                    let [rows, width] = [shape[0], shape[1]];

                    if !rows.is_multiple_of(codebooks) {
                        return Err(nim_error::Diagnostic::message(
                            "Parler output heads do not match the codebook count",
                        ));
                    }

                    let scheme = quantization_scheme(&shape, value, &tensor.name)?;
                    let source = tensor.clone();
                    let device = self.device.clone();
                    let dtype = DType::QFloat(scheme);
                    let length = bridge::data_len(dtype, &shape);
                    tensors.push(burn_pack::Tensor::deferred(
                        tensor.name.clone(),
                        dtype,
                        shape,
                        tensor.param_id,
                        length,
                        move || {
                            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                let data = bridge::to_data(&source)?;
                                let heads = Tensor::<2>::from_data(data, (&device, DType::F32)).reshape([
                                    codebooks,
                                    rows / codebooks,
                                    width,
                                ]);
                                // A common shift leaves each codebook's softmax unchanged and improves quantization resolution.
                                let centered = heads.clone() - heads.mean_dim(1);
                                let data = centered
                                    .reshape([rows, width])
                                    .try_into_data()
                                    .map_err(|error| burn_pack::Error::ValidationError(error.to_string()))?;
                                quantize_data::<2>(data, &device, scheme)
                            }));
                            result.unwrap_or_else(|_| {
                                Err(burn_pack::Error::ValidationError(format!(
                                    "output-head quantization failed for {}",
                                    source.name
                                )))
                            })
                        },
                    ));
                    continue;
                }
            }

            if shape.len() == 4 || (shape.len() == 3 && tensor.name.ends_with(".weight")) {
                let rows = shape[0];
                let width = shape[1..].iter().product::<usize>();
                let repeats = convolution_repeats(value, shape[1]);
                let expanded = width * repeats;
                let padded = expanded.next_multiple_of(8);
                let target = burn::tensor::Shape::new([rows, padded]);
                let scheme = quantization_scheme(target.as_slice(), value, &tensor.name)?;
                let source = tensor.clone();
                let device = self.device.clone();
                let dtype = DType::QFloat(scheme);
                let length = bridge::data_len(dtype, &target);
                tensors.push(burn_pack::Tensor::deferred(
                    tensor.name.clone(),
                    dtype,
                    target,
                    tensor.param_id,
                    length,
                    move || {
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            let data = bridge::to_data(&source)?;
                            let tensor = match source.shape.len() {
                                3 => Tensor::<3>::from_data(data, (&device, DType::F32)).reshape([rows, width]),
                                4 => Tensor::<4>::from_data(data, (&device, DType::F32)).reshape([rows, width]),
                                _ => unreachable!("convolution rank was validated"),
                            };

                            let tensor = if repeats == 1 {
                                tensor
                            } else {
                                tensor
                                    .reshape([rows, width, 1])
                                    .repeat_dim(2, repeats)
                                    .reshape([rows, expanded])
                            };

                            let tensor = if padded == expanded {
                                tensor
                            } else {
                                tensor.pad([(0, padded - expanded)], PadMode::Constant(0.0))
                            };

                            let data = tensor
                                .quantize_dynamic(&scheme)
                                .try_into_data()
                                .map_err(|error| burn_pack::Error::ValidationError(error.to_string()))?;
                            Ok(data.into_bytes())
                        }));
                        result.unwrap_or_else(|_| {
                            Err(burn_pack::Error::ValidationError(format!(
                                "convolution quantization failed for {}",
                                source.name
                            )))
                        })
                    },
                ));
                continue;
            }

            let scheme = quantization_scheme(shape.as_slice(), value, &tensor.name)?;
            let source = tensor.clone();
            let device = self.device.clone();
            let dtype = DType::QFloat(scheme);
            let length = bridge::data_len(dtype, &shape);
            let quantized = burn_pack::Tensor::deferred(tensor.name.clone(), dtype, shape, tensor.param_id, length, move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let data = bridge::to_data(&source)?;

                    match source.shape.len() {
                        2 => quantize_data::<2>(data, &device, scheme),
                        3 => quantize_data::<3>(data, &device, scheme),
                        4 => quantize_data::<4>(data, &device, scheme),
                        5 => quantize_data::<5>(data, &device, scheme),
                        6 => quantize_data::<6>(data, &device, scheme),
                        _ => Err(burn_pack::Error::ValidationError("unsupported tensor rank".into())),
                    }
                }));

                result.unwrap_or_else(|_| {
                    Err(burn_pack::Error::ValidationError(format!(
                        "quantization failed for {}",
                        source.name
                    )))
                })
            });
            tensors.push(quantized);
        }

        burn_pack::Writer::new(tensors)
            .write_to_file(path)
            .map_err(nim_error::Diagnostic::message)
    }

    async fn from_sources_cached(
        paths: Vec<(PathBuf, WeightFormat)>,
        identity: Option<Vec<SourceIdentity>>,
        device: Device,
        precision: Option<DType>,
    ) -> nim_error::Result<Self> {
        let Some(target) = quant_value(precision) else {
            return tokio::task::spawn_blocking(move || Self::from_sources(&paths, device, precision))
                .await
                .map_err(nim_error::Diagnostic::message)?;
        };

        if matches!(paths.as_slice(), [(_, WeightFormat::Packed)]) {
            let sources = paths.clone();
            let selected = device.clone();
            let weights = tokio::task::spawn_blocking(move || Self::from_sources(&sources, selected, precision))
                .await
                .map_err(nim_error::Diagnostic::message)??;

            let already_packed = weights.tensors.values().all(|tensor| match tensor.dtype {
                DType::QFloat(scheme) => scheme.value == target || preserve_matrix(&tensor.name, &tensor.shape, target),
                DType::F16 | DType::BF16 | DType::F32 | DType::F64 => {
                    tensor.shape.len() < 2
                        || tensor.name.ends_with("bias")
                        || tensor.name.ends_with(".alpha")
                        || preserve_matrix(&tensor.name, &tensor.shape, target)
                }
                _ => true,
            });

            if already_packed {
                return Ok(weights);
            }
        }

        let root = nim_ai::cache::dir()
            .or_else(dirs::cache_dir)
            .ok_or_else(|| nim_error::Diagnostic::message("model cache directory is unavailable"))?
            .join("nim-burn");
        crate::files::wait_for("preparing model weights", &format!("{precision:?}"), async move {
            tokio::task::spawn_blocking(move || Self::cached(&paths, identity.as_deref(), device, precision, &root))
                .await
                .map_err(nim_error::Diagnostic::message)?
        })
        .await
    }

    fn cached(
        paths: &[(PathBuf, WeightFormat)],
        identity: Option<&[SourceIdentity]>,
        device: Device,
        precision: Option<DType>,
        root: &Path,
    ) -> nim_error::Result<Self> {
        let label = match quant_value(precision) {
            Some(QuantValue::Q4S) => "Int4",
            Some(QuantValue::Q8S) => "Int8",
            _ => {
                return Err(nim_error::Diagnostic::message(
                    "quantized cache requires INT4 or INT8 precision",
                ));
            }
        };

        let scheme = match label {
            "Int4" => "q4s:preserve-existing:symmetric:packed-u32-0:block8:f32",
            "Int8" => "q8s:preserve-existing:symmetric:packed-u32-0:block32-16-8-4:f32",
            _ => unreachable!(),
        };

        std::fs::create_dir_all(root)?;
        let source_state = paths
            .iter()
            .map(|(path, _)| std::fs::metadata(path))
            .collect::<std::io::Result<Vec<_>>>()?;
        let key = memoized_source_digest(paths, identity, &source_state, label, root)?;
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join(format!("{key}.lock")))?;
        lock.lock()?;

        validate_source_state(paths, &source_state)?;

        let mut manifest_exists = false;
        let mut audio_policy_changed = false;

        for mapping in [AUDIO_MAPPING, DEFAULT_MAPPING] {
            let path = manifest_path(root, &key, label, scheme, mapping);
            manifest_exists |= path.exists();
            let entry = std::fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<CacheEntry>(&bytes).ok());

            if let Some(entry) = entry
                && entry.mapping == mapping
                && let Some(weights) = cached_weights(root, &entry, &key, label, scheme, device.clone(), precision)
            {
                if mapping == DEFAULT_MAPPING && weights.contains(MEL_FILTER) {
                    audio_policy_changed = true;
                    continue;
                }

                validate_source_state(paths, &source_state)?;
                tracing::info!(target: "nim_ai::models", ?precision, "using cached quantized model weights");
                return Ok(weights);
            }
        }

        if audio_policy_changed {
            tracing::info!(target: "nim_ai::models", ?precision, "rebuilding cached weights to preserve audio preprocessing");
        } else if manifest_exists {
            tracing::warn!(target: "nim_ai::models", ?precision, "cached model weights failed integrity validation; rebuilding");
        } else if root.join(format!("{key}.bpk")).is_file() {
            tracing::warn!(target: "nim_ai::models", ?precision, "legacy cached weights have no trusted checksum; retaining them and rebuilding");
        }

        tracing::info!(target: "nim_ai::models", ?precision, "converting model weights for the first load");
        let nonce = rand::random::<u64>();
        let temporary = root.join(format!(".{key}.{}-{nonce}.tmp", std::process::id()));
        let file = format!("{key}-{nonce}.bpk");
        let path = root.join(&file);
        let weights = Self::from_sources(paths, device.clone(), precision)?;
        let mapping = if weights.contains(MEL_FILTER) {
            AUDIO_MAPPING
        } else {
            DEFAULT_MAPPING
        };
        let manifest_path = manifest_path(root, &key, label, scheme, mapping);

        if let Err(error) = weights.write_quantized(&temporary) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }

        match source_digest(paths, label) {
            Ok(current) if current == key => {}
            Ok(_) => {
                let _ = std::fs::remove_file(&temporary);
                return Err(nim_error::Diagnostic::message("source weights changed during conversion"));
            }
            Err(error) => {
                let _ = std::fs::remove_file(&temporary);
                return Err(error);
            }
        }

        let sha256 = match file_digest(&temporary) {
            Ok(digest) => digest,
            Err(error) => {
                let _ = std::fs::remove_file(&temporary);
                return Err(error);
            }
        };

        if let Err(error) = validate_source_state(paths, &source_state) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }

        let legacy_file = format!("{key}.bpk");
        let legacy_path = root.join(&legacy_file);
        let file = if legacy_path.is_file() && file_digest(&legacy_path).ok().as_deref() == Some(&sha256) {
            legacy_file
        } else {
            if legacy_path.is_file() {
                tracing::warn!(target: "nim_ai::models", ?precision, "legacy cached weights do not match a fresh conversion; retaining them");
            }

            if let Err(error) = std::fs::hard_link(&temporary, &path) {
                let _ = std::fs::remove_file(&temporary);
                return Err(error.into());
            }

            file
        };

        std::fs::remove_file(&temporary)?;
        let entry = CacheEntry {
            version: 2,
            source: key.clone(),
            precision: label.to_string(),
            scheme: scheme.to_string(),
            mapping: mapping.to_string(),
            framework: "0.22.1".to_string(),
            file,
            sha256,
        };

        let loaded = cached_weights(root, &entry, &key, label, scheme, device, precision)
            .ok_or_else(|| nim_error::Diagnostic::message("converted model cache failed integrity validation"))?;
        validate_source_state(paths, &source_state)?;
        write_atomic(&manifest_path, &serde_json::to_vec(&entry)?)?;

        Ok(loaded)
    }

    fn from_sources(paths: &[(PathBuf, WeightFormat)], device: Device, precision: Option<DType>) -> nim_error::Result<Self> {
        let mut tensors = BTreeMap::new();

        for (path, format) in paths {
            let entries = match format {
                WeightFormat::SafeTensors => entries(&mut SafetensorsStore::from_file(path))?,
                WeightFormat::PyTorch => entries(&mut PytorchStore::from_file(path))?,
                WeightFormat::Packed => entries(&mut PackedStore::from_file(path))?,
            };

            for (name, tensor) in entries {
                if tensors.insert(name.clone(), tensor).is_some() {
                    return Err(nim_error::Diagnostic::message(format!("duplicate weight tensor `{name}`")));
                }
            }
        }

        if tensors.is_empty() {
            return Err(nim_error::Diagnostic::message("weight files contain no tensors"));
        }

        Ok(Self {
            tensors,
            device,
            precision,
            cache: None,
            packed: std::sync::Mutex::new(BTreeMap::new()),
        })
    }

    fn tensor_data(&self, tensor: &burn_pack::Tensor) -> nim_error::Result<burn::tensor::TensorData> {
        if let Some((path, expected)) = &self.cache
            && !same_file_state(expected, &std::fs::metadata(path)?)?
        {
            return Err(nim_error::Diagnostic::message(format!(
                "model cache changed before reading {}",
                path.display()
            )));
        }

        let mut data = bridge::to_data(tensor).map_err(nim_error::Diagnostic::message)?;

        if let Some((path, expected)) = &self.cache {
            let shape = data.shape().clone();
            let dtype = data.dtype();
            let bytes = data.into_bytes();

            bytes.read(Default::default()).map_err(|error| {
                nim_error::Diagnostic::message(format!("cannot read model cache {}: {error}", path.display()))
            })?;

            if !same_file_state(expected, &std::fs::metadata(path)?)? {
                return Err(nim_error::Diagnostic::message(format!(
                    "model cache changed while reading {}",
                    path.display()
                )));
            }

            data = burn::tensor::TensorData::try_from_bytes(bytes, shape, dtype)
                .map_err(|error| nim_error::Diagnostic::message(error.to_string()))?;
        }

        Ok(data)
    }
}

#[derive(Clone, Copy)]
enum WeightFormat {
    SafeTensors,
    PyTorch,
    Packed,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CacheEntry {
    version: u8,
    source: String,
    precision: String,
    scheme: String,
    mapping: String,
    framework: String,
    file: String,
    sha256: String,
}

struct SourceIdentity {
    #[cfg(unix)]
    uri: String,

    #[cfg(unix)]
    revision: String,

    #[cfg(unix)]
    blob: String,
}

#[cfg(unix)]
#[derive(serde::Serialize, serde::Deserialize)]
struct SourceMemo {
    version: u8,
    fingerprint: String,
    digest: String,
    checksum: String,
}

fn manifest_path(root: &Path, source: &str, label: &str, scheme: &str, mapping: &str) -> PathBuf {
    let mut hash = Sha256::new();
    hash.update(b"nim-weight-manifest-v2\0");
    hash.update(source.as_bytes());
    hash.update(label.as_bytes());
    hash.update(scheme.as_bytes());
    hash.update(mapping.as_bytes());
    hash.update(b"\0burn-0.22.1");
    root.join(format!("{:x}.json", hash.finalize()))
}

fn cached_weights(
    root: &Path,
    entry: &CacheEntry,
    source: &str,
    label: &str,
    scheme: &str,
    device: Device,
    precision: Option<DType>,
) -> Option<Weights> {
    if entry.version != 2
        || entry.source != source
        || entry.precision != label
        || entry.scheme != scheme
        || !matches!(entry.mapping.as_str(), DEFAULT_MAPPING | AUDIO_MAPPING)
        || entry.framework != "0.22.1"
        || !is_digest(&entry.sha256)
        || Path::new(&entry.file).components().count() != 1
        || !entry.file.ends_with(".bpk")
    {
        return None;
    }

    let path = root.join(&entry.file);
    let metadata = std::fs::metadata(&path).ok()?;

    if file_digest(&path).ok()? != entry.sha256 {
        return None;
    }

    if !same_file_state(&metadata, &std::fs::metadata(&path).ok()?).ok()? {
        return None;
    }

    let mut weights = Weights::from_paths(std::slice::from_ref(&path), device, precision).ok()?;

    if !same_file_state(&metadata, &std::fs::metadata(&path).ok()?).ok()? {
        return None;
    }

    weights.cache = Some((path, metadata));
    let value = quant_value(precision)?;
    let valid = weights.tensors.values().all(|tensor| match tensor.dtype {
        DType::QFloat(scheme) => scheme.value == value || preserve_matrix(&tensor.name, &tensor.shape, value),
        DType::F16 | DType::BF16 | DType::F32 | DType::F64 => {
            tensor.shape.len() < 2
                || tensor.name.ends_with("bias")
                || tensor.name.ends_with(".alpha")
                || preserve_matrix(&tensor.name, &tensor.shape, value)
        }
        _ => true,
    });

    valid.then_some(weights)
}

#[cfg(unix)]
async fn source_identity(repo: &dyn Repository, paths: &[(PathBuf, WeightFormat)]) -> Option<Vec<SourceIdentity>> {
    let mut identities = Vec::with_capacity(paths.len());

    for (path, _) in paths {
        if !tokio::fs::symlink_metadata(path).await.ok()?.file_type().is_symlink() {
            return None;
        }

        let snapshot = path.ancestors().find(|entry| {
            entry
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|name| name == "snapshots")
        })?;
        let revision = snapshot.file_name()?.to_str()?;

        if revision.len() != 40
            || !revision
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        {
            return None;
        }

        let relative = path.strip_prefix(snapshot).ok()?;
        let repository = snapshot.parent()?.parent()?;
        let canonical = tokio::fs::canonicalize(path).await.ok()?;
        let blobs = tokio::fs::canonicalize(repository.join("blobs")).await.ok()?;
        let blob = canonical.file_name()?.to_str()?;

        if canonical.parent()? != blobs || !is_digest(blob) {
            return None;
        }

        let resource = repo.resolve(relative).await.ok()?;
        let nim_ai::Uri::Http(uri) = &resource.uri else {
            return None;
        };

        let segments = uri.path_segments()?.collect::<Vec<_>>();

        if uri.scheme() != "https"
            || uri.host_str() != Some("huggingface.co")
            || uri.port().is_some()
            || !uri.username().is_empty()
            || uri.password().is_some()
            || uri.query().is_some()
            || uri.fragment().is_some()
            || segments.len() < 5
            || segments[2] != "resolve"
            || segments[3] != "main"
            || repository.file_name()?.to_str()? != format!("models--{}--{}", segments[0], segments[1])
            || Path::new(&segments[4..].join("/")) != relative
            || resource.path().ok()? != path
        {
            return None;
        }

        identities.push(SourceIdentity {
            uri: uri.to_string(),
            revision: revision.to_string(),
            blob: blob.to_string(),
        });
    }

    (!identities.is_empty()).then_some(identities)
}

#[cfg(not(unix))]
async fn source_identity(_repo: &dyn Repository, _paths: &[(PathBuf, WeightFormat)]) -> Option<Vec<SourceIdentity>> {
    None
}

#[cfg(unix)]
fn memoized_source_digest(
    paths: &[(PathBuf, WeightFormat)],
    identities: Option<&[SourceIdentity]>,
    state: &[std::fs::Metadata],
    label: &str,
    root: &Path,
) -> nim_error::Result<String> {
    use std::os::unix::fs::MetadataExt;

    let Some(identities) = identities.filter(|identities| identities.len() == paths.len() && state.len() == paths.len()) else {
        return source_digest(paths, label);
    };

    let mut hash = Sha256::new();
    hash.update(b"nim-source-memo-v1\0");
    hash.update(label.as_bytes());

    for ((identity, metadata), (_, format)) in identities.iter().zip(state).zip(paths) {
        for value in [&identity.uri, &identity.revision, &identity.blob] {
            hash.update((value.len() as u64).to_le_bytes());
            hash.update(value.as_bytes());
        }

        hash.update([match format {
            WeightFormat::SafeTensors => 0,
            WeightFormat::PyTorch => 1,
            WeightFormat::Packed => 2,
        }]);
        hash.update(metadata.dev().to_le_bytes());
        hash.update(metadata.ino().to_le_bytes());
        hash.update(metadata.len().to_le_bytes());
        hash.update(metadata.mtime().to_le_bytes());
        hash.update(metadata.mtime_nsec().to_le_bytes());
        hash.update(metadata.ctime().to_le_bytes());
        hash.update(metadata.ctime_nsec().to_le_bytes());
    }

    let fingerprint = format!("{:x}", hash.finalize());
    let index = root.join(format!("source-{fingerprint}.json"));
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(format!("source-{fingerprint}.lock")))?;
    lock.lock()?;
    validate_source_state(paths, state)?;

    if let Some(memo) = std::fs::read(&index)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SourceMemo>(&bytes).ok())
        && memo.version == 1
        && memo.fingerprint == fingerprint
        && is_digest(&memo.digest)
        && memo.checksum == source_memo_checksum(&fingerprint, &memo.digest)
    {
        validate_source_state(paths, state)?;
        return Ok(memo.digest);
    }

    let digest = source_digest(paths, label)?;

    for ((path, _), identity) in paths.iter().zip(identities) {
        if file_digest(path)? != identity.blob {
            tracing::warn!(target: "nim_ai::models", "source blob does not match its content identity; retaining full-hash validation");
            validate_source_state(paths, state)?;
            return Ok(digest);
        }
    }

    validate_source_state(paths, state)?;
    let memo = SourceMemo {
        version: 1,
        fingerprint: fingerprint.clone(),
        checksum: source_memo_checksum(&fingerprint, &digest),
        digest: digest.clone(),
    };

    write_atomic(&index, &serde_json::to_vec(&memo)?)?;

    Ok(digest)
}

#[cfg(not(unix))]
fn memoized_source_digest(
    paths: &[(PathBuf, WeightFormat)],
    _identities: Option<&[SourceIdentity]>,
    _state: &[std::fs::Metadata],
    label: &str,
    _root: &Path,
) -> nim_error::Result<String> {
    source_digest(paths, label)
}

#[cfg(unix)]
fn source_memo_checksum(fingerprint: &str, digest: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"nim-source-memo-checksum-v1\0");
    hash.update(fingerprint.as_bytes());
    hash.update(digest.as_bytes());
    format!("{:x}", hash.finalize())
}

fn source_digest(paths: &[(PathBuf, WeightFormat)], label: &str) -> nim_error::Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"nim-burn-v9\0");
    hash.update(label.as_bytes());
    let mut buffer = vec![0; 1024 * 1024];

    for (path, _) in paths {
        let mut file = std::fs::File::open(path)?;
        let before = file.metadata()?;

        if !same_file_state(&before, &std::fs::metadata(path)?)? {
            return Err(nim_error::Diagnostic::message(format!(
                "source weights changed while opening {}",
                path.display()
            )));
        }

        hash.update(before.len().to_le_bytes());

        loop {
            let count = file.read(&mut buffer)?;

            if count == 0 {
                break;
            }

            hash.update(&buffer[..count]);
        }

        let after = file.metadata()?;

        if !same_file_state(&before, &after)? || !same_file_state(&after, &std::fs::metadata(path)?)? {
            return Err(nim_error::Diagnostic::message(format!(
                "source weights changed while reading {}",
                path.display()
            )));
        }
    }

    Ok(format!("{:x}", hash.finalize()))
}

fn validate_source_state(paths: &[(PathBuf, WeightFormat)], expected: &[std::fs::Metadata]) -> nim_error::Result<()> {
    for ((path, _), metadata) in paths.iter().zip(expected) {
        if !same_file_state(metadata, &std::fs::metadata(path)?)? {
            return Err(nim_error::Diagnostic::message(format!(
                "source weights changed while preparing {}",
                path.display()
            )));
        }
    }

    Ok(())
}

fn file_digest(path: &Path) -> nim_error::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let before = file.metadata()?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1024 * 1024];

    loop {
        let count = file.read(&mut buffer)?;

        if count == 0 {
            break;
        }

        hash.update(&buffer[..count]);
    }

    let after = file.metadata()?;

    if !same_file_state(&before, &after)? || !same_file_state(&after, &std::fs::metadata(path)?)? {
        return Err(nim_error::Diagnostic::message(format!(
            "cache file changed while reading {}",
            path.display()
        )));
    }

    Ok(format!("{:x}", hash.finalize()))
}

fn same_file_state(left: &std::fs::Metadata, right: &std::fs::Metadata) -> nim_error::Result<bool> {
    if left.len() != right.len() || left.modified()? != right.modified()? {
        return Ok(false);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;

        if left.dev() != right.dev()
            || left.ino() != right.ino()
            || left.ctime() != right.ctime()
            || left.ctime_nsec() != right.ctime_nsec()
        {
            return Ok(false);
        }
    }

    Ok(true)
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn write_atomic(path: &Path, data: &[u8]) -> nim_error::Result<()> {
    let temporary = path.with_extension(format!("{}.{}.tmp", std::process::id(), rand::random::<u64>()));
    let result = (|| -> nim_error::Result<()> {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary)?;
        file.write_all(data)?;
        file.sync_all()?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }

    result
}

async fn contains_file(repo: &dyn Repository, available: &Option<BTreeSet<PathBuf>>, name: &str) -> bool {
    if let Some(available) = available {
        return available.contains(Path::new(name));
    }

    if name.ends_with(".safetensors") || name.ends_with(".bin") || name.ends_with(".bpk") {
        tracing::info!(target: "nim_ai::models", name, "checking model weights");
    }

    repo.exists(Path::new(name)).await
}

async fn shards(repo: &dyn Repository, name: &str, format: WeightFormat) -> nim_error::Result<Vec<(PathBuf, WeightFormat)>> {
    #[derive(serde::Deserialize)]
    struct Index {
        weight_map: BTreeMap<String, String>,
    }

    let index: Index = crate::files::json(repo, name).await?;
    let files = index.weight_map.into_values().collect::<BTreeSet<_>>();

    if files.is_empty() {
        return Err(nim_error::Diagnostic::message(format!(
            "checkpoint index `{name}` contains no weights"
        )));
    }

    let mut paths = Vec::with_capacity(files.len());

    for file in files {
        paths.push((crate::files::resolve(repo, &file).await?, format));
    }

    Ok(paths)
}

fn entries<S: ModuleStore>(store: &mut S) -> nim_error::Result<BTreeMap<String, burn_pack::Tensor>> {
    Ok(store.get_all_tensors().map_err(nim_error::Diagnostic::message)?.clone())
}

fn quant_value(precision: Option<DType>) -> Option<QuantValue> {
    match precision {
        Some(DType::QFloat(scheme)) if matches!(scheme.value, QuantValue::Q4S | QuantValue::Q8S) => Some(scheme.value),
        _ => None,
    }
}

fn supports_weight_storage(device: &Device, dtype: DType) -> bool {
    device.supports_dtype(dtype)
        || *device == Device::flex()
            && matches!(
                dtype,
                DType::QFloat(scheme)
                    if matches!(scheme.value, QuantValue::Q4S | QuantValue::Q8S)
                        && scheme.mode == burn::tensor::quantization::QuantMode::Symmetric
                        && burn::tensor::quantization::quantizable(&scheme)
            )
}

fn preserve_matrix(name: &str, shape: &[usize], value: QuantValue) -> bool {
    // Preserve audio preprocessing and unaligned relative-attention tables, but reject incompatible projections.
    name == MEL_FILTER
        || name.ends_with(".relative_attention_bias.weight")
            && shape.len() == 2
            && shape[1] != 0
            && !shape[1].is_multiple_of(QuantScheme::default().with_value(value).num_quants())
}

fn quantization_scheme(shape: &[usize], value: QuantValue, name: &str) -> nim_error::Result<QuantScheme> {
    let scheme = QuantScheme::default().with_value(value);

    if shape
        .last()
        .is_none_or(|size| *size == 0 || !size.is_multiple_of(scheme.num_quants()))
    {
        return Err(nim_error::Diagnostic::message(format!(
            "weight tensor `{name}` cannot use {value:?}: unsupported shape {shape:?}"
        )));
    }

    let width = *shape.last().expect("validated nonempty shape");
    let block = if value == QuantValue::Q4S {
        8
    } else {
        [32, 16, 8, 4]
            .into_iter()
            .find(|block| width.is_multiple_of(*block) && *block >= scheme.num_quants())
            .ok_or_else(|| nim_error::Diagnostic::message(format!("weight tensor `{name}` cannot use {value:?}")))?
    };

    Ok(scheme.per_block([block as u8], ScaleDtype::F32))
}

fn convolution_repeats(value: QuantValue, inputs: usize) -> usize {
    if value != QuantValue::Q4S {
        1
    } else if inputs == 1 {
        8
    } else {
        4
    }
}

fn requantize_data<const D: usize>(
    data: burn::tensor::TensorData,
    device: &Device,
    scheme: QuantScheme,
) -> Result<burn::tensor::Bytes, burn_pack::Error> {
    let dtype = data.dtype();
    let data = Tensor::<D>::from_data(data, (device, dtype))
        .dequantize()
        .cast(FloatDType::F32)
        .try_into_data()
        .map_err(|error| burn_pack::Error::ValidationError(error.to_string()))?;
    quantize_data::<D>(data, device, scheme)
}

fn quantize_data<const D: usize>(
    data: burn::tensor::TensorData,
    device: &Device,
    scheme: QuantScheme,
) -> Result<burn::tensor::Bytes, burn_pack::Error> {
    if D == 2 && matches!(scheme.value, QuantValue::Q4S | QuantValue::Q8S) {
        let shape = data.shape();
        let rows = shape[0];
        let width = shape[1];
        let count = rows * width;
        let values_length = count * scheme.value.size_bits() / 8;
        let block = scheme.block_size().expect("quantization is per block").num_elements();
        let scales_length = count / block * std::mem::size_of::<f32>();

        if !(values_length * 2).max(values_length + scales_length).is_multiple_of(16) {
            let padded_rows = rows.next_multiple_of(4);
            let tensor = Tensor::<2>::from_data(data, (device, DType::F32))
                .pad([(0, padded_rows - rows), (0, 0)], PadMode::Constant(0.0))
                .quantize_dynamic(&scheme);
            let padded = tensor
                .try_into_data()
                .map_err(|error| burn_pack::Error::ValidationError(error.to_string()))?;
            let padded_values = padded_rows * width * scheme.value.size_bits() / 8;
            let mut bytes = burn::tensor::Bytes::from_elems(padded.as_bytes()[..values_length].to_vec());
            bytes.extend_from_byte_slice_aligned(&padded.as_bytes()[padded_values..padded_values + scales_length], 4);
            return Ok(bytes);
        }
    }

    let tensor = Tensor::<D>::from_data(data, (device, DType::F32)).quantize_dynamic(&scheme);
    let data = tensor
        .try_into_data()
        .map_err(|error| burn_pack::Error::ValidationError(error.to_string()))?;

    if data.dtype() != DType::QFloat(scheme) {
        return Err(burn_pack::Error::ValidationError(
            "quantized tensor has an unexpected layout".into(),
        ));
    }

    Ok(data.into_bytes())
}
