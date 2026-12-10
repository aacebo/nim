#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Item {
    pub url: Option<String>,
    pub title: Option<String>,
    pub content: Option<String>,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}
