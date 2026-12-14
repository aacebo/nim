use base64::Engine;

use crate::{Context, TextEmbedOptions, Tool, ToolErased, ToolMatch, ToolProvider, ToolQuery};

pub struct McpToolProvider;

impl ToolProvider for McpToolProvider {
    fn exists<'a>(
        &'a self,
        ctx: &'a Context,
        name: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<bool>> + Send + 'a>> {
        Box::pin(async move {
            if name == "search_tool" {
                return Ok(true);
            }

            let Some((provider, name)) = name.split_once("_") else {
                return Err(nim_error::Diagnostic::message("invalid tool name"));
            };

            let client = ctx.mcp().get(provider)?;
            let tools = client.list_all_tools().await?;

            Ok(tools.iter().any(|t| t.name == name))
        })
    }

    fn list<'a>(
        &'a self,
        ctx: &'a Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<nim_chat::Tool>>> + Send + 'a>> {
        Box::pin(async move {
            let search = McpSearchTool::new(ctx.mcp().names()?);
            Ok(vec![ToolErased::to_chat_tool(&search)?])
        })
    }

    fn find<'a>(
        &'a self,
        ctx: &'a Context,
        name: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::Tool>> + Send + 'a>> {
        Box::pin(async move {
            if name == "search_tool" {
                return ToolErased::to_chat_tool(&McpSearchTool::new(ctx.mcp().names()?));
            }

            let (namespace, local_name) = name
                .split_once('_')
                .ok_or_else(|| nim_error::Diagnostic::message(format!("tool `{name}` not found")))?;
            let client = ctx.mcp().get(namespace)?;
            let tool = client
                .list_all_tools()
                .await?
                .into_iter()
                .find(|tool| tool.name == local_name)
                .ok_or_else(|| nim_error::Diagnostic::message(format!("tool `{name}` not found")))?;

            Ok(nim_chat::Tool {
                name: name.into(),
                description: tool.description.map(|value| value.into_owned()),
                params: tool.input_schema.as_ref().clone(),
            })
        })
    }

    fn call<'a>(
        &'a self,
        ctx: &'a Context,
        call: nim_chat::ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>> {
        Box::pin(async move {
            match call.name.as_str() {
                "search_tool" => Ok(ToolErased::call(
                    &McpSearchTool::new(ctx.mcp().names()?),
                    ctx,
                    serde_json::from_value(serde_json::Value::Object(call.args))?,
                )
                .await?),
                other if let Some((provider, name)) = other.split_once("_") => {
                    let provider = McpProviderTool {
                        namespace: provider.to_string(),
                        provider: ctx.mcp().get(provider)?,
                    };

                    Ok(Tool::call(
                        &provider,
                        ctx,
                        nim_chat::ToolCall {
                            id: call.id,
                            name: name.to_string(),
                            args: call.args,
                        },
                    )
                    .await?)
                }
                other => Err(nim_error::Diagnostic::message(format!(
                    "attempted call to unsupported tool `{other}`"
                ))),
            }
        })
    }
}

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
        "search_tool"
    }

    fn description(&self) -> String {
        "Find available tools by capability. This searches tool definitions, not the web or file contents.".into()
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

pub struct McpProviderTool {
    namespace: String,
    provider: std::sync::Arc<nim_mcp::McpClient>,
}

impl Tool for McpProviderTool {
    type Error = nim_error::Diagnostic;
    type Args = nim_chat::ToolCall;

    fn name(&self) -> &str {
        &self.namespace
    }

    fn description(&self) -> String {
        if let Some(instructions) = &self.provider.info().instructions {
            return instructions.clone();
        }

        format!("use to call tools in the `{}` namespace.", self.namespace)
    }

    fn parameters(&self) -> serde_json::Value {
        schemars::generate::SchemaSettings::default()
            .with(|settings| {
                settings.inline_subschemas = true;
                settings.meta_schema = None;
            })
            .into_generator()
            .into_root_schema_for::<Self::Args>()
            .to_value()
    }

    async fn call(&self, _ctx: &Context, call: Self::Args) -> Result<nim_chat::ChatMessageContent, Self::Error> {
        let out = self
            .provider
            .call_tool_once(nim_mcp::rmcp::model::CallToolRequestParams::new(call.name.clone()).with_arguments(call.args))
            .await?;

        let mut content = nim_chat::ChatMessageContent::Parts(Vec::new());
        let nim_mcp::rmcp::model::CallToolResponse::Complete(out) = out else {
            return Err(nim_error::Diagnostic::message(format!(
                "mcp tool call to `{}` could not be completed",
                call.name,
            )));
        };

        if let Some(is_error) = out.is_error
            && is_error
        {
            let message = out
                .content
                .iter()
                .filter_map(|block| match block {
                    nim_mcp::rmcp::model::ContentBlock::Text(value) => Some(value.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");

            return Err(nim_error::Diagnostic::message(format!(
                "mcp tool call to `{}` could not be completed: {}",
                call.name, message,
            )));
        }

        if let Some(json) = &out.structured_content {
            content.push(nim_chat::ChatMessageContentPart::Json { json: json.clone() });
        }

        for block in out.content {
            content.push(match block {
                nim_mcp::rmcp::model::ContentBlock::Text(v) => nim_chat::ChatMessageContentPart::Text { text: v.text },
                nim_mcp::rmcp::model::ContentBlock::Image(v) => nim_chat::ChatMessageContentPart::Image {
                    media: nim_chat::Media::Data {
                        name: None,
                        data: base64::engine::general_purpose::STANDARD.decode(v.data)?,
                        mime_type: v.mime_type,
                        summary: None,
                    },
                },
                nim_mcp::rmcp::model::ContentBlock::Audio(v) => nim_chat::ChatMessageContentPart::Audio {
                    media: nim_chat::Media::Data {
                        name: None,
                        data: base64::engine::general_purpose::STANDARD.decode(v.data)?,
                        mime_type: v.mime_type,
                        summary: None,
                    },
                },
                nim_mcp::rmcp::model::ContentBlock::Resource(v) => match v.resource.clone() {
                    nim_mcp::rmcp::model::ResourceContents::TextResourceContents { text, .. } => {
                        nim_chat::ChatMessageContentPart::Text { text }
                    }
                    nim_mcp::rmcp::model::ResourceContents::BlobResourceContents { mime_type, blob, .. } => {
                        match mime_type.as_ref() {
                            Some(mime_type) if mime_type.starts_with("image") => nim_chat::ChatMessageContentPart::Image {
                                media: nim_chat::Media::Data {
                                    name: None,
                                    mime_type: mime_type.clone(),
                                    data: base64::engine::general_purpose::STANDARD.decode(blob)?,
                                    summary: None,
                                },
                            },
                            Some(mime_type) if mime_type.starts_with("audio") => nim_chat::ChatMessageContentPart::Audio {
                                media: nim_chat::Media::Data {
                                    name: None,
                                    mime_type: mime_type.clone(),
                                    data: base64::engine::general_purpose::STANDARD.decode(blob)?,
                                    summary: None,
                                },
                            },
                            _ => nim_chat::ChatMessageContentPart::Text { text: blob },
                        }
                    }
                    _ => {
                        return Err(nim_error::Diagnostic::message(
                            "tool returned unsupported block resource content type",
                        ));
                    }
                },
                _ => return Err(nim_error::Diagnostic::message("tool returned unsupported block content type")),
            });
        }

        Ok(content)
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
