mod fetch;
mod search;

use fetch::*;
use search::*;

use crate::{Context, ToolErased, ToolProvider};

pub struct WebToolProvider;

impl ToolProvider for WebToolProvider {
    fn exists<'a>(
        &'a self,
        _ctx: &'a Context,
        name: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<bool>> + Send + 'a>> {
        Box::pin(async move { Ok(name == "web_search" || name == "web_fetch") })
    }

    fn list<'a>(
        &'a self,
        _ctx: &'a Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<nim_chat::Tool>>> + Send + 'a>> {
        Box::pin(async move {
            Ok(vec![
                ToolErased::to_chat_tool(&WebSearchTool)?,
                ToolErased::to_chat_tool(&WebFetchTool)?,
            ])
        })
    }

    fn call<'a>(
        &'a self,
        ctx: &'a Context,
        call: nim_chat::ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>> {
        Box::pin(async move {
            match call.name.as_str() {
                "web_search" => Ok(ToolErased::call(
                    &WebSearchTool,
                    ctx,
                    serde_json::from_value(serde_json::Value::Object(call.args))?,
                )
                .await?),
                "web_fetch" => Ok(ToolErased::call(
                    &WebFetchTool,
                    ctx,
                    serde_json::from_value(serde_json::Value::Object(call.args))?,
                )
                .await?),
                other => Err(nim_error::Diagnostic::message(format!("tool `{other}` not found"))),
            }
        })
    }
}
