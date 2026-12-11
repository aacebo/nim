#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpServerConfig {
    Http {
        url: String,

        #[serde(default)]
        headers: std::collections::BTreeMap<String, String>,
    },
    Stdio {
        command: String,

        #[serde(default)]
        args: Vec<String>,

        #[serde(default)]
        env: std::collections::BTreeMap<String, String>,
    },
}
