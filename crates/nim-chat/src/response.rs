#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, serde_valid::Validate, schemars::JsonSchema)]
pub struct Response<T> {
    #[serde(default)]
    pub meta: serde_json::Map<String, serde_json::Value>,
    pub usage: Usage,
    pub stop_reason: StopReason,
    pub body: T,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, serde_valid::Validate, schemars::JsonSchema)]
pub struct Usage {
    pub input_tokens: usize,
    pub output_tokens: usize,
    pub total_tokens: usize,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, serde_valid::Validate, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndToken,
    Repetition,
    TokenLimit,
}
