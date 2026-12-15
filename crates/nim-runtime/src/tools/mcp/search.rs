use crate::{Context, TextEmbedOptions, Tool, ToolMatch, ToolQuery};

pub struct McpSearchTool {
    namespaces: Vec<String>,
}

impl McpSearchTool {
    pub fn new(namespaces: impl IntoIterator<Item = String>) -> Self {
        Self {
            namespaces: namespaces.into_iter().collect(),
        }
    }
}

impl Tool for McpSearchTool {
    type Error = nim_error::Diagnostic;
    type Args = ToolQuery;

    fn name(&self) -> &str {
        "tool_search"
    }

    fn description(&self) -> String {
        "Find available tools for plug and play integrations.".into()
    }

    fn parameters(&self) -> serde_json::Value {
        schemars::json_schema!({
            "type": "object",
            "description": "a tool search query",
            "additionalProperties": false,
            "properties": {
                "text": {
                    "type": "string",
                    "minLength": 1,
                    "description": "the text to search tools using",
                    "examples": [
                        "Search emails by sender or subject",
                        "Create a GitHub pull request",
                        "Retrieve current weather conditions",
                        "Execute SQL queries against a database",
                        "Read the contents of a local file",
                        "Find available calendar events",
                        "Search the web for information",
                        "Send a message to a Slack channel",
                        "Generate an image from a text description",
                        "Retrieve historical stock prices",
                    ]
                },
                "namespace": {
                    "type": "string",
                    "enum": &self.namespaces,
                    "description": "the tool group name",
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "the maximum number of results to return",
                }
            },
            "required": ["text"],
        })
        .to_value()
    }

    async fn call(&self, ctx: &Context, q: Self::Args) -> Result<nim_chat::ChatMessageContent, Self::Error> {
        if q.limit == 0 {
            return Err(nim_error::Diagnostic::message("`query.limit` must be > 0"));
        }

        let mut namespaces = ctx.mcp().names()?;
        namespaces.sort();
        let mut tools = Vec::new();

        for namespace in namespaces {
            if q.namespace.as_ref().is_some_and(|value| value != &namespace) {
                continue;
            }

            let client = ctx.mcp().get(&namespace)?;

            for tool in client.list_all_tools().await? {
                tools.push(nim_chat::Tool {
                    name: format!("{}_{}", namespace, tool.name),
                    description: tool.description.map(|value| value.into_owned()),
                    params: tool.input_schema.as_ref().clone(),
                });
            }
        }

        if tools.is_empty() {
            return Ok(nim_chat::ChatMessageContent::String("no tools found matching query".into()));
        }

        let model = nim_ai::id(nim_models::bert::TOOLRET_MODEL)?;
        let options = TextEmbedOptions {
            model: model.clone(),
            embedding: nim_ai::EmbedOptions {
                mode: nim_ai::EmbedMode::Query,
                ..Default::default()
            },
        };

        let mut matches = Vec::with_capacity(tools.len());
        let embedding = ctx.pipelines().text().embed(&[q.text], options).await?;
        let query = embedding
            .first()
            .and_then(|value| value.vector.as_deref())
            .ok_or_else(|| nim_error::Diagnostic::message("failed to generate tool query embedding"))?;
        let options = TextEmbedOptions {
            model,
            embedding: nim_ai::EmbedOptions {
                mode: nim_ai::EmbedMode::Document,
                ..Default::default()
            },
        };

        for chunk in tools.chunks(16) {
            let descriptions = chunk.iter().map(serde_json::to_string).collect::<Result<Vec<_>, _>>()?;
            let vectors = ctx.pipelines().text().embed(&descriptions, options.clone()).await?;

            if vectors.len() != chunk.len() {
                return Err(nim_error::Diagnostic::message("tool embedding count does not match tools"));
            }

            for (tool, vector) in chunk.iter().zip(vectors) {
                let vector = vector
                    .vector
                    .ok_or_else(|| nim_error::Diagnostic::message("tool embedding is missing"))?;
                let score = cosine(query, &vector)?;

                matches.push(ToolMatch {
                    score,
                    tool: tool.clone(),
                });
            }
        }

        matches.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.tool.name.cmp(&b.tool.name)));
        matches.truncate(q.limit);

        Ok(nim_chat::ChatMessageContent::Parts(vec![
            nim_chat::ChatMessageContentPart::Json {
                json: serde_json::to_value(&matches)?,
            },
        ]))
    }
}

fn cosine(left: &[f32], right: &[f32]) -> nim_error::Result<f32> {
    if left.is_empty() || left.len() != right.len() || left.iter().chain(right).any(|value| !value.is_finite()) {
        return Err(nim_error::Diagnostic::message("invalid tool embeddings"));
    }

    let (mut dot, mut left_norm, mut right_norm) = (0.0_f64, 0.0_f64, 0.0_f64);

    for (left, right) in left.iter().zip(right) {
        let (left, right) = (f64::from(*left), f64::from(*right));
        dot += left * right;
        left_norm += left * left;
        right_norm += right * right;
    }

    if left_norm == 0.0 || right_norm == 0.0 {
        return Err(nim_error::Diagnostic::message("invalid tool embeddings"));
    }

    Ok((dot / (left_norm.sqrt() * right_norm.sqrt())) as f32)
}
