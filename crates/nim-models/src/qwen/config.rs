#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activation {
    Silu,
    Swish,
    Gelu,
    #[serde(alias = "gelu_new")]
    NewGelu,
    GeluPytorchTanh,
    Relu,
    Relu2,
    Relu6,
    Sigmoid,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub struct Config {
    pub vocab_size: usize,
    pub hidden_size: usize,
    pub intermediate_size: usize,
    pub num_hidden_layers: usize,
    pub num_attention_heads: usize,
    pub num_key_value_heads: usize,
    pub max_position_embeddings: usize,
    #[serde(default)]
    pub head_dim: usize,
    #[serde(default)]
    pub attention_bias: bool,
    #[serde(default = "default_sliding_window")]
    pub sliding_window: Option<usize>,
    #[serde(default)]
    pub tie_word_embeddings: bool,
    pub rope_theta: f64,
    #[serde(default)]
    pub rope_scaling: Option<serde_json::Value>,
    pub rms_norm_eps: f64,
    #[serde(default)]
    pub use_sliding_window: bool,
    #[serde(default = "default_max_window_layers")]
    pub max_window_layers: usize,
    pub hidden_act: Activation,
}

fn default_max_window_layers() -> usize {
    28
}

fn default_sliding_window() -> Option<usize> {
    Some(4096)
}
