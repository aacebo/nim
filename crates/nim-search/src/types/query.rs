use crate::Item;

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct Query {
    pub q: String,
    pub categories: Option<String>,
    pub engines: Option<String>,
    pub language: Option<String>,
    pub pageno: Option<usize>,
    pub time_range: Option<String>,
    pub safesearch: Option<u8>,
    pub theme: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct QueryResponse {
    pub query: String,
    pub results: Vec<Item>,
    pub answers: Vec<serde_json::Value>,
    pub corrections: Vec<String>,
    pub infoboxes: Vec<serde_json::Value>,
    pub suggestions: Vec<String>,
    pub unresponsive_engines: Vec<(String, String)>,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}
