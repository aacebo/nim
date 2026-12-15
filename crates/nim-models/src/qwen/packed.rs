use burn::backend::{BackendTypes, Cpu, cubecl::dtype_to_storage_type, ops::FloatTensorOps};
use burn::cubecl::{self as cubecl, prelude::*};
use burn::tensor::{DType, Device, FloatDType, Int, IntDType, Shape, Tensor, TensorData};

use super::formats::decode_other;

static PREFLIGHT: std::sync::OnceLock<std::sync::Mutex<Preflight>> = std::sync::OnceLock::new();

#[derive(Clone, Debug)]
pub struct Packed {
    words: <Cpu as BackendTypes>::IntTensorPrimitive,
    device: Device,
    rows: usize,
    width: usize,
    kind: u32,
    parallel: bool,
    max_grid_x: u32,
    max_grid_y: u32,
}

impl Packed {
    pub fn new(data: &[u8], kind: u32, shape: [usize; 2], device: &Device) -> nim_error::Result<Self> {
        let [rows, width] = shape;
        let (block, block_bytes) = match kind {
            2 => (32, 18),
            3 => (32, 20),
            6 => (32, 22),
            7 => (32, 24),
            8 => (32, 34),
            10 => (256, 84),
            11 => (256, 110),
            12 => (256, 144),
            13 => (256, 176),
            14 => (256, 210),
            _ => return Err(nim_error::Diagnostic::message(format!("unsupported GGUF tensor type {kind}"))),
        };

        let size = rows
            .checked_mul(width)
            .and_then(|size| size.checked_div(block))
            .and_then(|blocks| blocks.checked_mul(block_bytes));

        if rows == 0
            || width == 0
            || !width.is_multiple_of(block)
            || size != Some(data.len())
            || data.len() > u32::MAX as usize
            || rows.checked_mul(width).is_none_or(|count| count > u32::MAX as usize)
        {
            return Err(nim_error::Diagnostic::message("invalid GGUF packed matrix shape or length"));
        }

        let words = data
            .chunks(4)
            .map(|chunk| {
                let mut bytes = [0; 4];
                bytes[..chunk.len()].copy_from_slice(chunk);
                u32::from_le_bytes(bytes)
            })
            .collect::<Vec<_>>();
        let len = words.len();
        let words = Tensor::<1, Int>::from_data(TensorData::new(words, [len]), (device, DType::U32));
        let primitive = words
            .clone()
            .try_into_primitive::<Cpu>()
            .map_err(|error| nim_error::Diagnostic::message(format!("unsupported GGUF backend: {error:?}")))?;
        let (parallel, max_grid_x, max_grid_y) = configuration(&primitive, device)?;

        let packed = Self {
            words: primitive.clone(),
            device: device.clone(),
            rows,
            width,
            kind,
            parallel,
            max_grid_x,
            max_grid_y,
        };
        packed.preflight(block)?;

        Ok(packed)
    }

    pub fn linear(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, width] = input.dims();

        if width != self.width || input.device() != self.device {
            return Err(nim_error::Diagnostic::message("invalid GGUF linear input shape or device"));
        }

        let count = batch
            .checked_mul(seq)
            .and_then(|n| n.checked_mul(self.rows))
            .filter(|n| *n != 0 && *n <= u32::MAX as usize)
            .ok_or_else(|| nim_error::Diagnostic::message("GGUF linear output exceeds supported indexing"))?;

        if batch
            .checked_mul(seq)
            .and_then(|size| size.checked_mul(width))
            .is_none_or(|size| size > u32::MAX as usize)
        {
            return Err(nim_error::Diagnostic::message("GGUF linear input exceeds supported indexing"));
        }

        let mut input = input
            .cast(FloatDType::F32)
            .try_into_primitive::<Cpu>()
            .map_err(|error| nim_error::Diagnostic::message(format!("invalid GGUF backend tensor: {error:?}")))?;

        if input.meta.is_tiled() {
            return Err(nim_error::Diagnostic::message("GGUF linear input cannot use tiled storage"));
        }

        if !input.is_contiguous() {
            let contiguous =
                cubecl::std::tensor::into_contiguous(&input.client, input.clone().binding(), dtype_to_storage_type(input.dtype));
            input = <Cpu as BackendTypes>::FloatTensorPrimitive::new(
                input.client.clone(),
                contiguous.handle,
                *contiguous.metadata,
                input.device.clone(),
                input.dtype,
            );
        }

        let words = self.words.clone();
        let output = Cpu::float_empty(Shape::new([batch, seq, self.rows]), &input.device, FloatDType::F32);
        let client = input.client.clone();

        if self.parallel {
            let input_rows = batch * seq;
            let groups = input_rows
                .div_ceil(4)
                .checked_mul(self.rows)
                .ok_or_else(|| nim_error::Diagnostic::message("GGUF projection dispatch overflows"))?;
            let x = groups.min(self.max_grid_x as usize);
            let y = groups.div_ceil(x);

            if y > self.max_grid_y as usize {
                return Err(nim_error::Diagnostic::message(
                    "GGUF projection exceeds device dispatch limits",
                ));
            }

            parallel_linear_kernel::launch(
                &client,
                CubeCount::Static(x as u32, y as u32, 1),
                CubeDim::new_1d(64),
                words.into_buffer_arg(),
                input.into_buffer_arg(),
                output.clone().into_buffer_arg(),
                self.width as u32,
                self.rows as u32,
                input_rows as u32,
                self.kind,
            );
        } else {
            let cube_dim = CubeDim::new(&client, count);
            let cube_count = cubecl::calculate_cube_count_elemwise(&client, count, cube_dim);
            linear_kernel::launch(
                &client,
                cube_count,
                cube_dim,
                words.into_buffer_arg(),
                input.into_buffer_arg(),
                output.clone().into_buffer_arg(),
                self.width as u32,
                self.rows as u32,
                self.kind,
            );
        }

        Ok(Tensor::<3>::from_primitive::<Cpu>(output))
    }

    pub fn embedding(&self, ids: Tensor<2, Int>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq] = ids.dims();

        if ids.device() != self.device {
            return Err(nim_error::Diagnostic::message(
                "GGUF embedding indices are on a different device",
            ));
        }

        let count = batch
            .checked_mul(seq)
            .and_then(|n| n.checked_mul(self.width))
            .filter(|n| *n != 0 && *n <= u32::MAX as usize)
            .ok_or_else(|| nim_error::Diagnostic::message("GGUF embedding output exceeds supported indexing"))?;
        let mut ids = ids
            .cast(IntDType::I32)
            .try_into_primitive::<Cpu>()
            .map_err(|error| nim_error::Diagnostic::message(format!("invalid GGUF backend tensor: {error:?}")))?;

        if ids.meta.is_tiled() {
            return Err(nim_error::Diagnostic::message(
                "GGUF embedding indices cannot use tiled storage",
            ));
        }

        if !ids.is_contiguous() {
            let contiguous =
                cubecl::std::tensor::into_contiguous(&ids.client, ids.clone().binding(), dtype_to_storage_type(ids.dtype));
            ids = <Cpu as BackendTypes>::IntTensorPrimitive::new(
                ids.client.clone(),
                contiguous.handle,
                *contiguous.metadata,
                ids.device.clone(),
                ids.dtype,
            );
        }

        let words = self.words.clone();
        let output = Cpu::float_empty(Shape::new([batch, seq, self.width]), &ids.device, FloatDType::F32);
        let client = ids.client.clone();
        let cube_dim = CubeDim::new(&client, count);
        let cube_count = cubecl::calculate_cube_count_elemwise(&client, count, cube_dim);
        embedding_kernel::launch(
            &client,
            cube_count,
            cube_dim,
            words.into_buffer_arg(),
            ids.into_buffer_arg(),
            output.clone().into_buffer_arg(),
            self.width as u32,
            self.kind,
        );

        Ok(Tensor::<3>::from_primitive::<Cpu>(output))
    }

    fn preflight(&self, block: usize) -> nim_error::Result<()> {
        let mut state = PREFLIGHT
            .get_or_init(|| std::sync::Mutex::new(Preflight::default()))
            .lock()
            .map_err(|_| nim_error::Diagnostic::message("GGUF kernel preflight lock poisoned"))?;

        if let Some((_, reason)) = state.failed.iter().find(|(device, _)| *device == self.device) {
            return Err(nim_error::Diagnostic::message(format!(
                "GGUF device preflight previously failed: {reason}"
            )));
        }

        if state
            .ready
            .iter()
            .any(|(device, kind)| *device == self.device && *kind == self.kind)
        {
            return Ok(());
        }

        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.preflight_kernels(block))).unwrap_or_else(|error| {
                let reason = error
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| error.downcast_ref::<&str>().copied())
                    .unwrap_or("unknown backend panic");
                Err(nim_error::Diagnostic::message(format!(
                    "GGUF kernel preflight panicked: {reason}"
                )))
            });

        match result {
            Ok(()) => {
                state.ready.push((self.device.clone(), self.kind));
                Ok(())
            }
            Err(error) => {
                let reason = error.to_string();
                state.failed.push((self.device.clone(), reason.clone()));
                Err(nim_error::Diagnostic::message(format!(
                    "GGUF kernel preflight failed: {reason}"
                )))
            }
        }
    }

    fn preflight_kernels(&self, block: usize) -> nim_error::Result<()> {
        let input = Tensor::<3>::zeros([1, 4, block], (&self.device, DType::F32))
            .try_into_primitive::<Cpu>()
            .map_err(|error| nim_error::Diagnostic::message(format!("invalid GGUF preflight input: {error:?}")))?;
        let ids = Tensor::<2, Int>::zeros([1, 1], &self.device)
            .cast(IntDType::I32)
            .try_into_primitive::<Cpu>()
            .map_err(|error| nim_error::Diagnostic::message(format!("invalid GGUF preflight indices: {error:?}")))?;
        let output = Cpu::float_empty(Shape::new([1, 4, 1]), &input.device, FloatDType::F32);
        let embedded = Cpu::float_empty(Shape::new([1, 1, block]), &input.device, FloatDType::F32);
        let client = input.client.clone();

        if self.parallel {
            parallel_linear_kernel::launch(
                &client,
                CubeCount::Static(1, 1, 1),
                CubeDim::new_1d(64),
                self.words.clone().into_buffer_arg(),
                input.into_buffer_arg(),
                output.into_buffer_arg(),
                block as u32,
                1,
                4,
                self.kind,
            );
        } else {
            let dim = CubeDim::new(&client, 4);
            linear_kernel::launch(
                &client,
                cubecl::calculate_cube_count_elemwise(&client, 4, dim),
                dim,
                self.words.clone().into_buffer_arg(),
                input.into_buffer_arg(),
                output.into_buffer_arg(),
                block as u32,
                1,
                self.kind,
            );
        }

        let dim = CubeDim::new(&client, block);
        embedding_kernel::launch(
            &client,
            cubecl::calculate_cube_count_elemwise(&client, block, dim),
            dim,
            self.words.clone().into_buffer_arg(),
            ids.into_buffer_arg(),
            embedded.into_buffer_arg(),
            block as u32,
            self.kind,
        );

        self.device.sync().map_err(nim_error::Diagnostic::message)
    }
}

pub fn validate_device(device: &Device) -> nim_error::Result<()> {
    let probe = Tensor::<1, Int>::zeros([1], (device, DType::U32))
        .try_into_primitive::<Cpu>()
        .map_err(|error| nim_error::Diagnostic::message(format!("unsupported GGUF backend: {error:?}")))?;
    configuration(&probe, device)?;
    Ok(())
}

fn configuration(primitive: &<Cpu as BackendTypes>::IntTensorPrimitive, device: &Device) -> nim_error::Result<(bool, u32, u32)> {
    let hardware = &primitive.client.properties().hardware;
    let parallel = *device != Device::cpu();

    if hardware.max_cube_count.0 == 0
        || hardware.max_cube_count.1 == 0
        || parallel
            && (hardware.max_units_per_cube < 64 || hardware.max_cube_dim.0 < 64 || hardware.max_shared_memory_size < 1024)
    {
        return Err(nim_error::Diagnostic::message(
            "device does not support GGUF packed projection requirements",
        ));
    }

    Ok((parallel, hardware.max_cube_count.0, hardware.max_cube_count.1))
}

#[derive(Default)]
struct Preflight {
    ready: Vec<(Device, u32)>,
    failed: Vec<(Device, String)>,
}

// GGML block layouts and arithmetic follow Candle 0.11.1, MIT OR Apache-2.0.
#[cube]
fn byte(words: &[u32], index: u32) -> u32 {
    (words[usize::cast_from(index / 4)] >> ((index % 4) * 8)) & 255
}

#[cube]
fn half(words: &[u32], index: u32) -> f32 {
    let bits = byte(words, index) | (byte(words, index + 1) << 8);
    let sign = (bits & 32768) << 16;
    let exponent = (bits >> 10) & 31;
    let mantissa = bits & 1023;

    if exponent == 0 {
        let value = f32::cast_from(mantissa) * 0.000_000_059_604_645;
        if sign != 0 { -value } else { value }
    } else if exponent == 31 {
        f32::reinterpret(sign | 0x7f800000 | (mantissa << 13))
    } else {
        f32::reinterpret(sign | ((exponent + 112) << 23) | (mantissa << 13))
    }
}

#[cube]
fn value(words: &[u32], row: u32, column: u32, width: u32, kind: u32) -> f32 {
    let block = (row * width + column) / 256;
    let index = column % 256;

    if kind == 12 {
        let base = block * 144;
        let group = index / 32;
        let scale = if group < 4 {
            byte(words, base + 4 + group) & 63
        } else {
            (byte(words, base + 8 + group) & 15) | ((byte(words, base + group) >> 6) << 4)
        };
        let min = if group < 4 {
            byte(words, base + 8 + group) & 63
        } else {
            (byte(words, base + 8 + group) >> 4) | ((byte(words, base + 4 + group) >> 6) << 4)
        };
        let q = byte(words, base + 16 + (index / 64) * 32 + index % 32);
        let q = if (index / 32) & 1 == 0 { q & 15 } else { q >> 4 };
        half(words, base) * f32::cast_from(scale * q) - half(words, base + 2) * f32::cast_from(min)
    } else if kind == 14 {
        let base = block * 210;
        let half_index = index / 128;
        let lane = index % 32;
        let group = (index % 128) / 32;
        let low = byte(words, base + half_index * 64 + lane + (group % 2) * 32);
        let low = if group < 2 { low & 15 } else { low >> 4 };
        let high = (byte(words, base + 128 + half_index * 32 + lane) >> (group * 2)) & 3;
        let quant = i32::cast_from(low | (high << 4)) - 32;
        let scale = byte(words, base + 192 + index / 16);
        let scale = i32::cast_from(scale ^ 128) - 128;
        half(words, base + 208) * f32::cast_from(scale * quant)
    } else {
        decode_other(words, row, column, width, kind)
    }
}

#[cube(launch)]
fn linear_kernel(words: &[u32], input: &[f32], output: &mut [f32], width: u32, rows: u32, kind: u32) {
    if ABSOLUTE_POS >= output.len() {
        terminate!();
    }

    let pos = u32::cast_from(ABSOLUTE_POS);
    let row = pos % rows;
    let batch = pos / rows;
    let mut sum = 0.0f32;

    for col in 0..width {
        sum += input[usize::cast_from(batch * width + col)] * value(words, row, col, width, kind);
    }

    output[ABSOLUTE_POS] = sum;
}

#[cube(launch)]
fn parallel_linear_kernel(words: &[u32], input: &[f32], output: &mut [f32], width: u32, rows: u32, input_rows: u32, kind: u32) {
    let group = CUBE_POS_X + CUBE_POS_Y * CUBE_COUNT_X;
    let row = group % rows;
    let start = (group / rows) * 4;
    let mut shared = Shared::<[f32]>::new_slice(256usize);
    let mut sum0 = 0.0f32;
    let mut sum1 = 0.0f32;
    let mut sum2 = 0.0f32;
    let mut sum3 = 0.0f32;
    let mut col = UNIT_POS;

    while col < width && start < input_rows {
        let weight = value(words, row, col, width, kind);
        sum0 += input[usize::cast_from(start * width + col)] * weight;

        if start + 1 < input_rows {
            sum1 += input[usize::cast_from((start + 1) * width + col)] * weight;
        }

        if start + 2 < input_rows {
            sum2 += input[usize::cast_from((start + 2) * width + col)] * weight;
        }

        if start + 3 < input_rows {
            sum3 += input[usize::cast_from((start + 3) * width + col)] * weight;
        }

        col += 64;
    }

    let lane = usize::cast_from(UNIT_POS);
    shared[lane] = sum0;
    shared[64 + lane] = sum1;
    shared[128 + lane] = sum2;
    shared[192 + lane] = sum3;
    sync_cube();
    let mut stride = 32u32;

    while stride > 0 {
        if UNIT_POS < stride {
            let other = usize::cast_from(UNIT_POS + stride);
            shared[lane] += shared[other];
            shared[64 + lane] += shared[64 + other];
            shared[128 + lane] += shared[128 + other];
            shared[192 + lane] += shared[192 + other];
        }

        sync_cube();
        stride /= 2;
    }

    if UNIT_POS == 0 && start < input_rows {
        output[usize::cast_from(start * rows + row)] = shared[0];

        if start + 1 < input_rows {
            output[usize::cast_from((start + 1) * rows + row)] = shared[64];
        }

        if start + 2 < input_rows {
            output[usize::cast_from((start + 2) * rows + row)] = shared[128];
        }

        if start + 3 < input_rows {
            output[usize::cast_from((start + 3) * rows + row)] = shared[192];
        }
    }
}

#[cube(launch)]
fn embedding_kernel(words: &[u32], ids: &[i32], output: &mut [f32], width: u32, kind: u32) {
    if ABSOLUTE_POS >= output.len() {
        terminate!();
    }

    let pos = u32::cast_from(ABSOLUTE_POS);
    let row = u32::cast_from(ids[usize::cast_from(pos / width)]);
    output[ABSOLUTE_POS] = value(words, row, pos % width, width, kind);
}
