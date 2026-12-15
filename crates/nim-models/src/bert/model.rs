use burn::nn::{
    activation::ActivationConfig,
    transformer::{TransformerEncoder, TransformerEncoderConfig, TransformerEncoderInput},
};
use burn::tensor::{Device, Int, Tensor, TensorData, activation, module};

use nim_ai::Forward;

use crate::bf16_storage::StoredWeight;
use crate::encoder::{EncoderLinear, EncoderNorm, as_f32};
use crate::weights::Weights;

use super::config::{BertActivation, BertConfig};

pub struct Bert {
    inner: BertNetwork,
}

pub struct BertClassifierHead {
    device: Device,
    pooler: Option<EncoderLinear>,
    classifier: EncoderLinear,
}

struct BertNetwork {
    device: Device,
    words: StoredWeight<2>,
    positions: StoredWeight<2>,
    types: StoredWeight<2>,
    norm: EncoderNorm,
    encoder: Encoder,
    padding_position: Option<usize>,
}

struct BertLayer {
    query: EncoderLinear,
    key: EncoderLinear,
    value: EncoderLinear,
    attention: EncoderLinear,
    attention_norm: EncoderNorm,
    intermediate: EncoderLinear,
    output: EncoderLinear,
    output_norm: EncoderNorm,
    heads: usize,
    activation: BertActivation,
}

enum Encoder {
    Module(TransformerEncoder),
    Layers(Vec<BertLayer>),
}

impl Bert {
    pub fn forward(&self, ids: &Tensor<2, Int>, mask: &Tensor<2, Int>) -> nim_error::Result<Tensor<3>> {
        let [batch, seq] = ids.dims();

        if mask.dims() != [batch, seq] {
            return Err(nim_error::Diagnostic::message("invalid BERT attention mask"));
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
        let mask = mask
            .clone()
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec_as::<i64>()
            .map_err(nim_error::Diagnostic::message)?
            .into_iter()
            .map(u32::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        self.inner.forward_native(&ids, &mask, None, batch, seq)
    }

    pub fn forward_with_types(
        &self,
        ids: &Tensor<2, Int>,
        mask: &Tensor<2, Int>,
        types: &Tensor<2, Int>,
    ) -> nim_error::Result<Tensor<3>> {
        let [batch, seq] = ids.dims();

        if mask.dims() != [batch, seq] || types.dims() != [batch, seq] {
            return Err(nim_error::Diagnostic::message("invalid BERT input shape"));
        }

        let values = [ids, mask, types]
            .into_iter()
            .map(|value| {
                value
                    .clone()
                    .try_into_data()
                    .map_err(nim_error::Diagnostic::message)?
                    .try_to_vec_as::<i64>()
                    .map_err(nim_error::Diagnostic::message)?
                    .into_iter()
                    .map(u32::try_from)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(nim_error::Diagnostic::from)
            })
            .collect::<nim_error::Result<Vec<_>>>()?;
        self.inner
            .forward_native(&values[0], &values[1], Some(&values[2]), batch, seq)
    }

    pub fn forward_encodings(&self, encodings: &[tokenizers::Encoding]) -> nim_error::Result<Tensor<3>> {
        let batch = encodings.len();
        let seq = encodings.iter().map(|encoding| encoding.get_ids().len()).max().unwrap_or(0);
        let mut ids = Vec::with_capacity(batch * seq);
        let mut mask = Vec::with_capacity(batch * seq);
        let mut types = Vec::with_capacity(batch * seq);

        for encoding in encodings {
            let length = encoding.get_ids().len();

            if encoding.get_attention_mask().len() != length || encoding.get_type_ids().len() != length {
                return Err(nim_error::Diagnostic::message("invalid BERT encoding"));
            }

            ids.extend_from_slice(encoding.get_ids());
            mask.extend_from_slice(encoding.get_attention_mask());
            types.extend_from_slice(encoding.get_type_ids());
            let padding = u32::try_from(self.inner.padding_position.unwrap_or(0)).map_err(nim_error::Diagnostic::from)?;
            ids.extend(std::iter::repeat_n(padding, seq - length));
            mask.extend(std::iter::repeat_n(0, seq - length));
            types.extend(std::iter::repeat_n(0, seq - length));
        }

        self.inner.forward_native(&ids, &mask, Some(&types), batch, seq)
    }

    pub fn new(weights: &crate::weights::Weights, device: burn::tensor::Device, config: &BertConfig) -> nim_error::Result<Self> {
        Ok(Self {
            inner: BertNetwork::new(weights, config, device)?,
        })
    }
}

impl Forward for Bert {
    type Input = (Tensor<2, Int>, Tensor<2, Int>);
    type Output = Tensor<3>;

    fn forward(&self, (ids, mask): Self::Input) -> nim_error::Result<Self::Output> {
        self.forward(&ids, &mask)
    }
}

impl BertNetwork {
    fn new(weights: &Weights, config: &BertConfig, device: Device) -> nim_error::Result<Self> {
        if config.num_attention_heads == 0 || !config.hidden_size.is_multiple_of(config.num_attention_heads) {
            return Err(nim_error::Diagnostic::message(
                "BERT hidden size must be divisible by its attention heads",
            ));
        }

        let prefix = if weights.contains("embeddings.word_embeddings.weight") {
            ""
        } else if weights.contains("roberta.embeddings.word_embeddings.weight") {
            "roberta."
        } else {
            "bert."
        };

        let embeddings = format!("{prefix}embeddings");
        let encoder_prefix = format!("{prefix}encoder.layer.");
        let encoder = if weights.is_f32_prefix(&encoder_prefix) {
            let activation = match config.hidden_act {
                BertActivation::Gelu => ActivationConfig::Gelu,
                BertActivation::GeluApproximate => ActivationConfig::GeluApproximate,
                BertActivation::Relu => ActivationConfig::Relu,
            };
            let mut encoder = TransformerEncoderConfig::new(
                config.hidden_size,
                config.intermediate_size,
                config.num_attention_heads,
                config.num_hidden_layers,
            )
            .with_dropout(0.0)
            .with_norm_first(false)
            .with_activation(activation)
            .with_layer_norm_eps(config.layer_norm_eps)
            .init(&device);

            for (index, layer) in encoder.layers.iter_mut().enumerate() {
                let source = BertLayer::new(weights, config, &format!("{encoder_prefix}{index}"))?;
                layer.mha.query = source.query.into_module()?;
                layer.mha.key = source.key.into_module()?;
                layer.mha.value = source.value.into_module()?;
                layer.mha.output = source.attention.into_module()?;
                layer.mha.min_float = f32::MIN as f64;
                layer.norm_1 = source.attention_norm.into_module(&device)?;
                layer.pwff.linear_inner = source.intermediate.into_module()?;
                layer.pwff.linear_outer = source.output.into_module()?;
                layer.norm_2 = source.output_norm.into_module(&device)?;
            }
            Encoder::Module(encoder)
        } else {
            let mut layers = Vec::with_capacity(config.num_hidden_layers);

            for index in 0..config.num_hidden_layers {
                layers.push(BertLayer::new(weights, config, &format!("{encoder_prefix}{index}"))?);
            }

            Encoder::Layers(layers)
        };

        Ok(Self {
            device,
            words: weights.parameter(
                &format!("{embeddings}.word_embeddings.weight"),
                [config.vocab_size, config.hidden_size],
                true,
            )?,
            positions: weights.parameter(
                &format!("{embeddings}.position_embeddings.weight"),
                [config.max_position_embeddings, config.hidden_size],
                true,
            )?,
            types: weights.parameter(
                &format!("{embeddings}.token_type_embeddings.weight"),
                [config.type_vocab_size, config.hidden_size],
                true,
            )?,
            norm: EncoderNorm::new(
                weights,
                &format!("{embeddings}.LayerNorm"),
                config.hidden_size,
                config.layer_norm_eps,
            )?,
            encoder,
            padding_position: (config.model_type == nim_ai::ModelType::Roberta).then_some(config.pad_token_id),
        })
    }

    fn forward_native(
        &self,
        ids: &[u32],
        mask: &[u32],
        types: Option<&[u32]>,
        batch: usize,
        seq: usize,
    ) -> nim_error::Result<Tensor<3>> {
        if batch == 0
            || seq == 0
            || batch.checked_mul(seq) != Some(ids.len())
            || mask.len() != ids.len()
            || self.padding_position.is_none() && seq > self.positions.dims()[0]
            || ids.iter().any(|id| *id as usize >= self.words.dims()[0])
            || mask.iter().any(|value| *value > 1)
            || mask.chunks_exact(seq).any(|row| row.iter().all(|value| *value == 0))
            || types.is_some_and(|values| {
                values.len() != ids.len() || values.iter().any(|value| *value as usize >= self.types.dims()[0])
            })
        {
            return Err(nim_error::Diagnostic::message("invalid BERT input or attention mask"));
        }

        let positions = if let Some(padding) = self.padding_position {
            let mut positions = Vec::with_capacity(ids.len());

            for row in ids.chunks_exact(seq) {
                let mut position = padding;

                for value in row {
                    if *value as usize != padding {
                        position = position
                            .checked_add(1)
                            .ok_or_else(|| nim_error::Diagnostic::message("position overflow"))?;
                    }

                    let position_id = if *value as usize == padding { padding } else { position };

                    if position_id >= self.positions.dims()[0] {
                        return Err(nim_error::Diagnostic::message("RoBERTa input exceeds available positions"));
                    }

                    positions.push(position_id as i64);
                }
            }

            Some(positions)
        } else {
            None
        };

        let ids = Tensor::<2, Int>::from_data(
            TensorData::new(ids.iter().map(|id| *id as i64).collect(), [batch, seq]),
            &self.device,
        );
        let mask = Tensor::<2, Int>::from_data(
            TensorData::new(mask.iter().map(|id| *id as i64).collect(), [batch, seq]),
            &self.device,
        );
        let positions = match positions {
            Some(positions) => Tensor::<2, Int>::from_data(TensorData::new(positions, [batch, seq]), &self.device),
            None => Tensor::<1, Int>::arange(0..seq as i64, &self.device)
                .unsqueeze_dim::<2>(0)
                .repeat_dim(0, batch),
        };
        let types = match types {
            Some(types) => Tensor::<2, Int>::from_data(
                TensorData::new(types.iter().map(|value| i64::from(*value)).collect(), [batch, seq]),
                &self.device,
            ),
            None => Tensor::<2, Int>::zeros([batch, seq], &self.device),
        };
        let words = module::embedding(as_f32(self.words.value()?), ids);
        let positions = module::embedding(as_f32(self.positions.value()?), positions);
        let types = module::embedding(as_f32(self.types.value()?), types);
        let mut hidden = self.norm.forward(words + positions + types)?;
        let mask = mask.equal_elem(0);

        match &self.encoder {
            Encoder::Module(encoder) => hidden = encoder.forward(TransformerEncoderInput::new(hidden).mask_pad(mask)),
            Encoder::Layers(layers) => {
                let mask = mask.unsqueeze_dims::<4>(&[1, 2]);

                for layer in layers {
                    hidden = layer.forward(hidden, mask.clone())?;
                }
            }
        }

        Ok(hidden)
    }
}

impl BertClassifierHead {
    pub fn new(weights: &Weights, device: Device, hidden: usize, labels: usize) -> nim_error::Result<Self> {
        let pooler = if weights.contains("pooler.dense.weight") {
            Some(EncoderLinear::new(weights, "pooler.dense", hidden, hidden)?)
        } else if weights.contains("bert.pooler.dense.weight") {
            Some(EncoderLinear::new(weights, "bert.pooler.dense", hidden, hidden)?)
        } else {
            None
        };

        Ok(Self {
            device,
            pooler,
            classifier: EncoderLinear::new(weights, "classifier", hidden, labels)?,
        })
    }

    pub fn roberta(weights: &Weights, device: Device, hidden: usize, labels: usize) -> nim_error::Result<Self> {
        Ok(Self {
            device,
            pooler: Some(EncoderLinear::new(weights, "classifier.dense", hidden, hidden)?),
            classifier: EncoderLinear::new(weights, "classifier.out_proj", hidden, labels)?,
        })
    }

    pub fn forward(&self, input: Tensor<3>) -> nim_error::Result<Tensor<3>> {
        let mut output = input.to_device(&self.device);

        if let Some(pooler) = &self.pooler {
            output = pooler.forward(output)?.tanh();
        }

        self.classifier.forward(output)
    }
}

impl BertLayer {
    fn new(weights: &Weights, config: &BertConfig, name: &str) -> nim_error::Result<Self> {
        let hidden = config.hidden_size;
        let intermediate = config.intermediate_size;

        Ok(Self {
            query: EncoderLinear::new(weights, &format!("{name}.attention.self.query"), hidden, hidden)?,
            key: EncoderLinear::new(weights, &format!("{name}.attention.self.key"), hidden, hidden)?,
            value: EncoderLinear::new(weights, &format!("{name}.attention.self.value"), hidden, hidden)?,
            attention: EncoderLinear::new(weights, &format!("{name}.attention.output.dense"), hidden, hidden)?,
            attention_norm: EncoderNorm::new(
                weights,
                &format!("{name}.attention.output.LayerNorm"),
                hidden,
                config.layer_norm_eps,
            )?,
            intermediate: EncoderLinear::new(weights, &format!("{name}.intermediate.dense"), hidden, intermediate)?,
            output: EncoderLinear::new(weights, &format!("{name}.output.dense"), intermediate, hidden)?,
            output_norm: EncoderNorm::new(weights, &format!("{name}.output.LayerNorm"), hidden, config.layer_norm_eps)?,
            heads: config.num_attention_heads,
            activation: config.hidden_act,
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
        let scores = (query.matmul(key.swap_dims(2, 3)) / (head_size as f32).sqrt()).mask_fill(mask, f32::MIN);
        let context = activation::softmax(scores, 3)
            .matmul(value)
            .swap_dims(1, 2)
            .reshape([batch, seq, hidden]);
        let hidden = self.attention_norm.forward(self.attention.forward(context)? + input)?;
        let intermediate = self.intermediate.forward(hidden.clone())?;
        let intermediate = match self.activation {
            BertActivation::Gelu => activation::gelu(intermediate),
            BertActivation::GeluApproximate => activation::gelu_approximate(intermediate),
            BertActivation::Relu => activation::relu(intermediate),
        };

        self.output_norm.forward(self.output.forward(intermediate)? + hidden)
    }
}
