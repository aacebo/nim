mod execute;
mod search;

use execute::*;
use search::*;

use crate::{Context, Tool, ToolErased, ToolProvider};

pub struct McpToolProvider;

impl ToolProvider for McpToolProvider {
    fn exists<'a>(
        &'a self,
        ctx: &'a Context,
        name: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<bool>> + Send + 'a>> {
        Box::pin(async move {
            if name == "tool_search" {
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
            if name == "tool_search" {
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
                "tool_search" => Ok(ToolErased::call(
                    &McpSearchTool::new(ctx.mcp().names()?),
                    ctx,
                    serde_json::from_value(serde_json::Value::Object(call.args))?,
                )
                .await?),
                other if let Some((provider, name)) = other.split_once("_") => {
                    let provider = McpExecuteTool::new(provider, ctx.mcp().get(provider)?);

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
