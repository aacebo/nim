use burn::tensor::{Device, Int, Tensor, TensorData};
use tokenizers::Encoding;

pub struct Batch {
    pub ids: Tensor<2, Int>,
    pub mask: Tensor<2, Int>,
}

impl Batch {
    /// Pads a set of encodings to a common length and stacks them into `(batch, seq)` tensors.
    /// `mask` is the standard keep-mask: 1 for real tokens, 0 for padding.
    pub fn new(encodings: Vec<Encoding>, device: &Device) -> nim_error::Result<Self> {
        let width = encodings.iter().map(|e| e.get_ids().len()).max().unwrap_or(0);
        let mut ids: Vec<i64> = Vec::with_capacity(encodings.len() * width);
        let mut mask: Vec<i64> = Vec::with_capacity(encodings.len() * width);

        for encoding in &encodings {
            let encoded = encoding.get_ids();

            if encoding.get_attention_mask().len() != encoded.len() {
                return Err(nim_error::Diagnostic::message("attention mask does not match input IDs"));
            }

            ids.extend(encoded.iter().map(|value| i64::from(*value)));
            mask.extend(encoding.get_attention_mask().iter().map(|value| i64::from(*value)));

            for _ in encoded.len()..width {
                ids.push(0);
                mask.push(0);
            }
        }

        let shape = [encodings.len(), width];

        Ok(Self {
            ids: Tensor::from_data(TensorData::new(ids, shape), device),
            mask: Tensor::from_data(TensorData::new(mask, shape), device),
        })
    }

    /// Returns the usual batch and its padded token-type IDs.
    pub fn with_type_ids(
        encodings: Vec<Encoding>,
        device: &Device,
        padding_id: u32,
    ) -> nim_error::Result<(Self, Tensor<2, Int>)> {
        let width = encodings.iter().map(|encoding| encoding.get_ids().len()).max().unwrap_or(0);
        let mut ids = Vec::with_capacity(encodings.len() * width);
        let mut mask = Vec::with_capacity(encodings.len() * width);
        let mut types = Vec::with_capacity(encodings.len() * width);

        for encoding in &encodings {
            if encoding.get_type_ids().len() != encoding.get_ids().len()
                || encoding.get_attention_mask().len() != encoding.get_ids().len()
            {
                return Err(nim_error::Diagnostic::message("encoding masks do not match input IDs"));
            }

            ids.extend(encoding.get_ids().iter().map(|value| i64::from(*value)));
            mask.extend(encoding.get_attention_mask().iter().map(|value| i64::from(*value)));
            types.extend(encoding.get_type_ids().iter().map(|value| i64::from(*value)));
            ids.extend(std::iter::repeat_n(i64::from(padding_id), width - encoding.get_ids().len()));
            mask.extend(std::iter::repeat_n(0, width - encoding.get_ids().len()));
            types.extend(std::iter::repeat_n(0, width - encoding.get_ids().len()));
        }

        let shape = [encodings.len(), width];
        let batch = Self {
            ids: Tensor::from_data(TensorData::new(ids, shape), device),
            mask: Tensor::from_data(TensorData::new(mask, shape), device),
        };
        Ok((batch, Tensor::from_data(TensorData::new(types, shape), device)))
    }

    /// The inverse of `mask`: 1 where a position must be IGNORED. DistilBert wants this form.
    pub fn padding(&self) -> nim_error::Result<Tensor<2, Int>> {
        let ones = Tensor::ones_like(&self.mask);
        Ok(ones - self.mask.clone())
    }
}
