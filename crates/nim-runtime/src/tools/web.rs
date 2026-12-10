use crate::{Context, Tool};

pub struct WebSearch {
    client: std::sync::Arc<dyn nim_search::Search>,
}

impl WebSearch {
    pub fn new(client: std::sync::Arc<dyn nim_search::Search>) -> Self {
        Self { client }
    }
}

impl Tool for WebSearch {
    type Error = nim_error::Diagnostic;
    type Args = nim_search::Query;

    fn name(&self) -> &'static str {
        "web_search"
    }

    fn description(&self) -> String {
        "search the web".into()
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!(schemars::json_schema!({
            "type": "object",
            "title": "Web Search Query",
            "description": "search the web for some query",
            "required": ["q"],
            "additionalProperties": false,
            "properties": {
                "q": {
                    "type": "string",
                    "description": "The search query.",
                    "minLength": 1
                },
                "categories": {
                    "type": "string",
                    "description": "Comma-separated search categories, such as general, images, videos, news, science, it, music, files, map and social media.",
                    "examples": ["general", "general,news"]
                },
                "engines": {
                    "type": "string",
                    "description": "Comma-separated search engine names.",
                    "examples": ["brave", "google,bing,brave"]
                },
                "language": {
                    "type": "string",
                    "description": "Search language or locale code.",
                    "examples": ["all", "en", "en-US", "fr", "de"]
                },
                "pageno": {
                    "type": "integer",
                    "description": "The search results page number.",
                    "minimum": 1,
                    "default": 1
                },
                "time_range": {
                    "type": "string",
                    "description": "Restrict results by publication time where supported.",
                    "enum": ["day", "week", "month", "year"]
                },
                "safesearch": {
                    "type": "integer",
                    "description": "Content filtering level: 0 for disabled, 1 for moderate, 2 for strict.",
                    "enum": [0, 1, 2]
                },
                "theme": {
                    "type": "string",
                    "description": "The SearXNG instance rendering theme.",
                    "default": "simple"
                }
            }
        }))
    }

    async fn call(&self, _ctx: &Context, args: Self::Args) -> Result<nim_chat::ChatMessageContent, Self::Error> {
        let res = self.client.search(args).await?;
        Ok(nim_chat::ChatMessageContent::Parts(vec![
            nim_chat::ChatMessageContentPart::Json {
                json: serde_json::to_value(&res.results)?,
            },
        ]))
    }
}
