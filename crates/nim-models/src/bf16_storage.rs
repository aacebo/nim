use burn::backend::{Cpu, ops::FloatTensorOps};
use burn::cubecl::{self as cubecl, prelude::*};
use burn::tensor::{DType, FloatDType, Int, Shape, Tensor};

#[derive(Clone, Debug)]
pub enum StoredWeight<const D: usize> {
    Native(Tensor<D>),
    Packed { data: Tensor<1, Int>, shape: [usize; D] },
}

impl<const D: usize> StoredWeight<D> {
    pub fn dtype(&self) -> DType {
        match self {
            Self::Native(tensor) => tensor.dtype(),
            Self::Packed { .. } => DType::BF16,
        }
    }

    pub fn dims(&self) -> [usize; D] {
        match self {
            Self::Native(tensor) => tensor.dims(),
            Self::Packed { shape, .. } => *shape,
        }
    }

    pub fn value(&self) -> nim_error::Result<Tensor<D>> {
        match self {
            Self::Native(tensor) => Ok(tensor.clone()),
            Self::Packed { data, shape } => {
                let elements = shape
                    .iter()
                    .try_fold(1usize, |total, dimension| total.checked_mul(*dimension))
                    .ok_or_else(|| nim_error::Diagnostic::message("packed BF16 shape overflows"))?;
                Ok(unpack(data.clone(), elements)?.reshape(*shape))
            }
        }
    }

    pub fn reshape<const N: usize>(self, shape: [usize; N]) -> nim_error::Result<StoredWeight<N>> {
        let current = self
            .dims()
            .iter()
            .try_fold(1usize, |total, dimension| total.checked_mul(*dimension));
        let target = shape
            .iter()
            .try_fold(1usize, |total, dimension| total.checked_mul(*dimension));

        if current.is_none() || current != target {
            return Err(nim_error::Diagnostic::message("invalid packed BF16 reshape"));
        }

        Ok(match self {
            Self::Native(tensor) => StoredWeight::Native(tensor.reshape(shape)),
            Self::Packed { data, .. } => StoredWeight::Packed { data, shape },
        })
    }
}

fn unpack(input: Tensor<1, Int>, elements: usize) -> nim_error::Result<Tensor<1>> {
    let [words] = input.dims();

    if input.dtype() != DType::I32 || words != elements.div_ceil(2) {
        return Err(nim_error::Diagnostic::message("invalid packed BF16 tensor"));
    }

    let input = input
        .try_into_primitive::<Cpu>()
        .map_err(|err| nim_error::Diagnostic::message(format!("{err:?}")))?;

    if input.meta.is_tiled() || !input.is_contiguous() {
        return Err(nim_error::Diagnostic::message("packed BF16 tensor must be contiguous"));
    }

    let output = Cpu::float_empty(Shape::new([elements]), &input.device, FloatDType::F32);

    if elements != 0 {
        let client = input.client.clone();
        let cube_dim = CubeDim::new(&client, elements);
        let cube_count = cubecl::calculate_cube_count_elemwise(&client, elements, cube_dim);

        let launched = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            unpack_kernel::launch(
                &client,
                cube_count,
                cube_dim,
                input.into_buffer_arg(),
                output.clone().into_buffer_arg(),
            );
        }));

        if let Err(err) = launched {
            let reason = err
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| err.downcast_ref::<&str>().copied())
                .unwrap_or("unknown error");
            return Err(nim_error::Diagnostic::message(format!(
                "packed BF16 conversion launch failed: {reason}"
            )));
        }

        burn::tensor::try_read_sync(client.sync_buffers([&output.handle]))
            .ok_or_else(|| nim_error::Diagnostic::message("cannot synchronously validate packed BF16 conversion"))?
            .map_err(nim_error::Diagnostic::message)?;
    }

    Ok(Tensor::<1>::from_primitive::<Cpu>(output))
}

#[cube(launch)]
fn unpack_kernel(input: &[u32], output: &mut [f32]) {
    if ABSOLUTE_POS >= output.len() {
        terminate!();
    }

    let word = input[ABSOLUTE_POS / 2];
    let shift = u32::cast_from(ABSOLUTE_POS % 2) * 16;
    let bits = ((word >> shift) & 0xffff) << 16;
    output[ABSOLUTE_POS] = f32::reinterpret(bits);
}
