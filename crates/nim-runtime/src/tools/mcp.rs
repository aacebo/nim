use base64::Engine;

use crate::{Context, ToolProvider};

pub struct McpToolProvider;

impl ToolProvider for McpToolProvider {
    fn exists<'a>(
        &'a self,
        ctx: &'a Context,
        name: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<bool>> + Send + 'a>> {
        Box::pin(async move {
            let Some((provider, name)) = name.split_once(".") else {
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
            let mut tools = Vec::new();

            for name in ctx.mcp().names()? {
                let client = ctx.mcp().get(&name)?;
                let client_tools = client.list_all_tools().await?;

                for tool in client_tools {
                    tools.push(nim_chat::Tool {
                        name: format!("{name}.{}", tool.name),
                        description: tool.description.clone().map(|v| v.to_string()),
                        params: tool
                            .input_schema
                            .iter()
                            .map(|(key, value)| (key.to_string(), value.clone()))
                            .collect(),
                    });
                }
            }

            Ok(tools)
        })
    }

    fn call<'a>(
        &'a self,
        ctx: &'a Context,
        call: nim_chat::ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>> {
        Box::pin(async move {
            let Some((provider, name)) = call.name.split_once(".") else {
                return Err(nim_error::Diagnostic::message("invalid tool name"));
            };

            let client = ctx.mcp().get(provider)?;
            let out = client
                .call_tool_once(nim_mcp::rmcp::model::CallToolRequestParams::new(name.to_string()).with_arguments(call.args))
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
        })
    }
}
