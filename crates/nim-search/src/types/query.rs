use crate::{Category, Item, SafeSearch, TimeRange};

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(title = "Web Search Query", description = "search the web for some query", extend("additionalProperties" = false))]
pub struct Query {
    #[serde(alias = "text")]
    #[schemars(description = "The search query.", length(min = 1))]
    pub q: String,

    #[serde(default)]
    #[schemars(with = "String", description = "Search language or locale code.", extend("examples" = ["all", "en", "en-US", "fr", "de"]), transform = remove_default)]
    pub language: Option<String>,

    #[serde(default)]
    #[schemars(with = "TimeRange", description = "Restrict results by publication time where supported.", transform = remove_default)]
    pub time_range: Option<TimeRange>,

    #[serde(default)]
    #[schemars(description = "Search categories. Omit to use the default category.", extend("examples" = [["general"], ["general", "news"]]))]
    pub categories: Vec<Category>,

    #[serde(default)]
    #[schemars(description = "The search results page number.", range(min = 1), extend("default" = 1))]
    pub pageno: usize,

    #[serde(default)]
    #[schemars(description = "Content filtering level: 0 for disabled, 1 for moderate, 2 for strict.")]
    pub safesearch: SafeSearch,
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

fn remove_default(schema: &mut schemars::Schema) {
    if let Some(object) = schema.as_object_mut() {
        object.remove("default");
    }
}
