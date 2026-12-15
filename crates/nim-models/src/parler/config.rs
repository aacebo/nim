use nim_ai::{ModelId, Repository};

#[derive(Debug, Clone, serde::Deserialize)]
pub struct ModelConfig {
    pub decoder_start_token_id: u32,
    pub pad_token_id: u32,
    pub decoder: DecoderConfig,
    pub text_encoder: T5Config,
    pub vocab_size: usize,
    pub audio_encoder: DacConfig,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DecoderConfig {
    pub vocab_size: usize,
    pub max_position_embeddings: usize,
    pub num_hidden_layers: usize,
    pub ffn_dim: usize,
    pub num_attention_heads: usize,
    pub num_key_value_heads: Option<usize>,
    pub num_cross_attention_key_value_heads: Option<usize>,
    pub activation_function: Activation,
    pub hidden_size: usize,
    pub num_codebooks: usize,
    pub rope_embeddings: bool,
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activation {
    Relu,
    Gelu,
    #[serde(alias = "gelu_new")]
    NewGelu,
    GeluPytorchTanh,
    Silu,
    Swish,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct T5Config {
    pub vocab_size: usize,
    pub d_model: usize,
    pub d_kv: usize,
    pub d_ff: usize,
    pub num_layers: usize,
    pub num_heads: usize,
    pub relative_attention_num_buckets: usize,
    #[serde(default = "default_relative_distance")]
    pub relative_attention_max_distance: usize,
    pub layer_norm_epsilon: f64,
    #[serde(default = "default_feed_forward")]
    pub feed_forward_proj: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct DacConfig {
    pub num_codebooks: usize,
    pub codebook_size: usize,
    pub latent_dim: usize,
    pub sampling_rate: u32,
}

#[derive(Debug, Clone)]
pub struct ParlerConfig {
    pub model: ModelConfig,
    pub description_model: ModelId,
}

impl ParlerConfig {
    pub async fn new(repo: &dyn Repository) -> nim_error::Result<Self> {
        let mut value: serde_json::Value = crate::files::json(repo, "config.json").await?;
        let encoder = value
            .get_mut("audio_encoder")
            .and_then(serde_json::Value::as_object_mut)
            .ok_or_else(|| nim_error::Diagnostic::message("Parler configuration has no audio encoder"))?;
        let count = encoder.get("n_codebooks").cloned().unwrap_or(serde_json::Value::from(9));
        let hidden = encoder.get("hidden_size").cloned().unwrap_or(serde_json::Value::from(1024));
        encoder.entry("num_codebooks").or_insert(count);
        encoder.entry("latent_dim").or_insert(hidden);
        encoder.entry("model_bitrate").or_insert(serde_json::Value::from(0));
        encoder.entry("frame_rate").or_insert(serde_json::Value::from(0));
        let description_model = value
            .pointer("/text_encoder/_name_or_path")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| nim_error::Diagnostic::message("Parler configuration has no description tokenizer"))?;
        let description_model = description_model.parse()?;
        let model = serde_json::from_value(value)?;

        Ok(Self {
            model,
            description_model,
        })
    }
}

fn default_relative_distance() -> usize {
    128
}

fn default_feed_forward() -> String {
    String::from("relu")
}
