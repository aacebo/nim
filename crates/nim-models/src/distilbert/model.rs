use burn::tensor::{Device, Int, Tensor, TensorData, activation, module};

use nim_ai::Forward;

use crate::bf16_storage::StoredWeight;
use crate::encoder::{EncoderLinear, EncoderNorm, as_f32};
use crate::weights::Weights;

use super::config::{DistilBertActivation, DistilBertConfig};

pub struct DistilBert {
    inner: DistilBertNetwork,
}

pub struct DistilBertClassifierHead {
    device: Device,
    pre_classifier: Option<EncoderLinear>,
    classifier: EncoderLinear,
}

struct DistilBertNetwork {
    device: Device,
    words: StoredWeight<2>,
    positions: StoredWeight<2>,
    norm: EncoderNorm,
    layers: Vec<DistilLayer>,
}

struct DistilLayer {
    query: EncoderLinear,
    key: EncoderLinear,
    value: EncoderLinear,
    attention: EncoderLinear,
    attention_norm: EncoderNorm,
    intermediate: EncoderLinear,
    output: EncoderLinear,
    output_norm: EncoderNorm,
    heads: usize,
    activation: DistilBertActivation,
}

impl DistilBert {
    pub fn forward_encodings(&self, encodings: &[tokenizers::Encoding]) -> nim_error::Result<Tensor<3>> {
        let batch = encodings.len();
        let seq = encodings.iter().map(|encoding| encoding.get_ids().len()).max().unwrap_or(0);
        let mut ids = Vec::with_capacity(batch * seq);
        let mut padding = Vec::with_capacity(batch * seq);

        for encoding in encodings {
            let length = encoding.get_ids().len();

            if encoding.get_attention_mask().len() != length || encoding.get_attention_mask().iter().any(|value| *value > 1) {
                return Err(nim_error::Diagnostic::message("invalid DistilBERT encoding"));
            }

            ids.extend_from_slice(encoding.get_ids());
            padding.extend(encoding.get_attention_mask().iter().map(|value| 1 - value));
            ids.extend(std::iter::repeat_n(0, seq - length));
            padding.extend(std::iter::repeat_n(1, seq - length));
        }

        self.inner.forward_native(&ids, &padding, batch, seq)
    }

    pub fn forward(&self, ids: &Tensor<2, Int>, padding: &Tensor<2, Int>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq] = ids.dims();

        if padding.dims() != [batch, seq] {
            return Err(nim_error::Diagnostic::message("invalid DistilBERT padding mask"));
        }

        let ids = ids
            .clone()
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec_as::<i64>()
            .map_err(nim_error::Diagnostic::message)?
            .into_iter()
            .map(u32::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        let padding = padding
            .clone()
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec_as::<i64>()
            .map_err(nim_error::Diagnostic::message)?
            .into_iter()
            .map(u32::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        self.inner.forward_native(&ids, &padding, batch, seq)
    }

    pub fn new(
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
        config: &DistilBertConfig,
    ) -> nim_error::Result<Self> {
        Ok(Self {
            inner: DistilBertNetwork::new(weights, config, device)?,
        })
    }
}

impl Forward for DistilBert {
    type Input = (Tensor<2, Int>, Tensor<2, Int>);
    type Output = Tensor<3>;

    fn forward(&self, (ids, padding): Self::Input) -> nim_error::Result<Self::Output> {
        self.forward(&ids, &padding)
    }
}

impl DistilBertNetwork {
    fn new(weights: &Weights, config: &DistilBertConfig, device: Device) -> nim_error::Result<Self> {
        if config.n_heads == 0 || !config.dim.is_multiple_of(config.n_heads) {
            return Err(nim_error::Diagnostic::message(
                "DistilBERT hidden size must be divisible by its attention heads",
            ));
        }

        let prefix = if weights.contains("embeddings.word_embeddings.weight") {
            ""
        } else {
            "distilbert."
        };

        let embeddings = format!("{prefix}embeddings");
        let mut layers = Vec::with_capacity(config.n_layers);

        for index in 0..config.n_layers {
            layers.push(DistilLayer::new(
                weights,
                config,
                &format!("{prefix}transformer.layer.{index}"),
            )?);
        }

        Ok(Self {
            device,
            words: weights.parameter(
                &format!("{embeddings}.word_embeddings.weight"),
                [config.vocab_size, config.dim],
                true,
            )?,
            positions: weights.parameter(
                &format!("{embeddings}.position_embeddings.weight"),
                [config.max_position_embeddings, config.dim],
                true,
            )?,
            norm: EncoderNorm::new(weights, &format!("{embeddings}.LayerNorm"), config.dim, 1e-12)?,
            layers,
        })
    }

    fn forward_native(&self, ids: &[u32], padding: &[u32], batch: usize, seq: usize) -> nim_error::Result<Tensor<3>> {
        if batch == 0
            || seq == 0
            || batch.checked_mul(seq) != Some(ids.len())
            || padding.len() != ids.len()
            || seq > self.positions.dims()[0]
            || ids.iter().any(|id| *id as usize >= self.words.dims()[0])
            || padding.iter().any(|value| *value > 1)
            || padding.chunks_exact(seq).any(|row| row.iter().all(|value| *value == 1))
        {
            return Err(nim_error::Diagnostic::message("invalid DistilBERT input shape"));
        }

        let ids = Tensor::<2, Int>::from_data(
            TensorData::new(ids.iter().map(|id| *id as i64).collect(), [batch, seq]),
            &self.device,
        );
        let padding = Tensor::<2, Int>::from_data(
            TensorData::new(padding.iter().map(|value| *value as i64).collect(), [batch, seq]),
            &self.device,
        );
        let positions = Tensor::<1, Int>::arange(0..seq as i64, &self.device)
            .unsqueeze_dim::<2>(0)
            .repeat_dim(0, batch);
        let words = module::embedding(as_f32(self.words.value()?), ids);
        let positions = module::embedding(as_f32(self.positions.value()?), positions);
        let mut hidden = self.norm.forward(words + positions)?;
        let mask = padding.greater_elem(0).unsqueeze_dims::<4>(&[1, 2]);

        for layer in &self.layers {
            hidden = layer.forward(hidden, mask.clone())?;
        }

        Ok(hidden)
    }
}

impl DistilBertClassifierHead {
    pub fn new(weights: &Weights, device: Device, hidden: usize, labels: usize) -> nim_error::Result<Self> {
        let pre_classifier = if weights.contains("pre_classifier.weight") {
            Some(EncoderLinear::new(weights, "pre_classifier", hidden, hidden)?)
        } else {
            None
        };

        Ok(Self {
            device,
            pre_classifier,
            classifier: EncoderLinear::new(weights, "classifier", hidden, labels)?,
        })
    }

    pub fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let mut output = input.to_device(&self.device);

        if let Some(pre_classifier) = &self.pre_classifier {
            output = activation::relu(pre_classifier.forward(output)?);
        }

        self.classifier.forward(output)
    }
}

impl DistilLayer {
    fn new(weights: &Weights, config: &DistilBertConfig, name: &str) -> nim_error::Result<Self> {
        let hidden = config.dim;
        let intermediate = config.hidden_dim;

        Ok(Self {
            query: EncoderLinear::new(weights, &format!("{name}.attention.q_lin"), hidden, hidden)?,
            key: EncoderLinear::new(weights, &format!("{name}.attention.k_lin"), hidden, hidden)?,
            value: EncoderLinear::new(weights, &format!("{name}.attention.v_lin"), hidden, hidden)?,
            attention: EncoderLinear::new(weights, &format!("{name}.attention.out_lin"), hidden, hidden)?,
            attention_norm: EncoderNorm::new(weights, &format!("{name}.sa_layer_norm"), hidden, 1e-12)?,
            intermediate: EncoderLinear::new(weights, &format!("{name}.ffn.lin1"), hidden, intermediate)?,
            output: EncoderLinear::new(weights, &format!("{name}.ffn.lin2"), intermediate, hidden)?,
            output_norm: EncoderNorm::new(weights, &format!("{name}.output_layer_norm"), hidden, 1e-12)?,
            heads: config.n_heads,
            activation: config.activation,
        })
    }

    fn forward(&self, input: Tensor<3>, mask: Tensor<4, burn::tensor::Bool>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq, hidden] = input.dims();
        let head_size = hidden / self.heads;
        let project = |layer: &EncoderLinear| -> nim_error::Result<Tensor<4>> {
            Ok(layer
                .forward(input.clone())?
                .reshape([batch, seq, self.heads, head_size])
                .swap_dims(1, 2))
        };

        let query = project(&self.query)?;
        let key = project(&self.key)?;
        let value = project(&self.value)?;
        let scores = (query.matmul(key.swap_dims(2, 3)) / (head_size as f32).sqrt()).mask_fill(mask, f32::NEG_INFINITY);
        let context = activation::softmax(scores, 3)
            .matmul(value)
            .swap_dims(1, 2)
            .reshape([batch, seq, hidden]);
        let hidden = self.attention_norm.forward(self.attention.forward(context)? + input)?;
        let intermediate = self.intermediate.forward(hidden.clone())?;
        let intermediate = match self.activation {
            DistilBertActivation::Gelu | DistilBertActivation::GeluApproximate => activation::gelu_approximate(intermediate),
            DistilBertActivation::Relu => activation::relu(intermediate),
        };

        self.output_norm.forward(self.output.forward(intermediate)? + hidden)
    }
}
