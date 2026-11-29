use std::collections::HashMap;

use candle_transformers::models::bert;

use nim_ai::models::ModelType;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BertConfig {
    pub vocab_size: usize,
    pub hidden_size: usize,
    pub num_hidden_layers: usize,
    pub num_attention_heads: usize,
    pub intermediate_size: usize,
    pub hidden_act: BertActivation,
    pub hidden_dropout_prob: f64,
    pub max_position_embeddings: usize,
    pub type_vocab_size: usize,
    pub initializer_range: f64,
    pub layer_norm_eps: f64,
    pub pad_token_id: usize,
    #[serde(default)]
    pub classifier_dropout: Option<f64>,
    #[serde(default)]
    pub model_type: ModelType,
    #[serde(default)]
    pub id2label: HashMap<String, String>,
}

impl BertConfig {
    pub fn vocab_size(mut self, vocab_size: usize) -> Self {
        self.vocab_size = vocab_size;
        self
    }

    pub fn hidden_size(mut self, hidden_size: usize) -> Self {
        self.hidden_size = hidden_size;
        self
    }

    pub fn num_hidden_layers(mut self, layers: usize) -> Self {
        self.num_hidden_layers = layers;
        self
    }

    pub fn num_attention_heads(mut self, heads: usize) -> Self {
        self.num_attention_heads = heads;
        self
    }

    pub fn intermediate_size(mut self, size: usize) -> Self {
        self.intermediate_size = size;
        self
    }

    pub fn hidden_act(mut self, act: BertActivation) -> Self {
        self.hidden_act = act;
        self
    }

    pub fn max_position_embeddings(mut self, positions: usize) -> Self {
        self.max_position_embeddings = positions;
        self
    }

    pub fn id2label(mut self, id2label: HashMap<String, String>) -> Self {
        self.id2label = id2label;
        self
    }

    /// `id2label` is keyed by stringified index; flatten it into a dense, ordered Vec.
    pub fn labels(&self) -> nim_error::Result<Vec<String>> {
        let mut labels = vec![String::new(); self.id2label.len()];

        for (index, label) in &self.id2label {
            let index: usize = index.parse()?;
            let slot = labels
                .get_mut(index)
                .ok_or_else(|| nim_error::Diagnostic::message(format!("label index out of range: {index}")))?;

            *slot = label.clone();
        }

        Ok(labels)
    }
}

impl Default for BertConfig {
    fn default() -> Self {
        Self {
            vocab_size: 30_522,
            hidden_size: 768,
            num_hidden_layers: 12,
            num_attention_heads: 12,
            intermediate_size: 3_072,
            hidden_act: BertActivation::Gelu,
            hidden_dropout_prob: 0.1,
            max_position_embeddings: 512,
            type_vocab_size: 2,
            initializer_range: 0.02,
            layer_norm_eps: 1e-12,
            pad_token_id: 0,
            classifier_dropout: None,
            model_type: ModelType::Bert,
            id2label: HashMap::new(),
        }
    }
}

impl From<&BertConfig> for bert::Config {
    fn from(config: &BertConfig) -> Self {
        Self {
            vocab_size: config.vocab_size,
            hidden_size: config.hidden_size,
            num_hidden_layers: config.num_hidden_layers,
            num_attention_heads: config.num_attention_heads,
            intermediate_size: config.intermediate_size,
            hidden_act: config.hidden_act.into(),
            hidden_dropout_prob: config.hidden_dropout_prob,
            max_position_embeddings: config.max_position_embeddings,
            type_vocab_size: config.type_vocab_size,
            initializer_range: config.initializer_range,
            layer_norm_eps: config.layer_norm_eps,
            pad_token_id: config.pad_token_id,
            position_embedding_type: bert::PositionEmbeddingType::Absolute,
            use_cache: false,
            classifier_dropout: config.classifier_dropout,
            model_type: Some(config.model_type.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BertActivation {
    Gelu,
    #[serde(rename = "gelu_approximate")]
    GeluApproximate,
    Relu,
}

impl From<BertActivation> for bert::HiddenAct {
    fn from(activation: BertActivation) -> Self {
        match activation {
            BertActivation::Gelu => Self::Gelu,
            BertActivation::GeluApproximate => Self::GeluApproximate,
            BertActivation::Relu => Self::Relu,
        }
    }
}
