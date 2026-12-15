use crate::{Context, Tool};

pub struct McpExecuteTool {
    namespace: String,
    provider: std::sync::Arc<nim_mcp::McpClient>,
}

impl McpExecuteTool {
    pub fn new(namespace: impl std::fmt::Display, provider: std::sync::Arc<nim_mcp::McpClient>) -> Self {
        Self {
            namespace: namespace.to_string(),
            provider,
        }
    }
}

impl Tool for McpExecuteTool {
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
        use base64::Engine;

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
