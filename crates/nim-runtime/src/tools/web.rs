use nim_search::Search;

use crate::{Context, Tool, ToolErased, ToolProvider};

pub struct WebToolProvider;

impl ToolProvider for WebToolProvider {
    fn exists<'a>(
        &'a self,
        _ctx: &'a Context,
        name: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<bool>> + Send + 'a>> {
        Box::pin(async move { Ok(name == "web_search") })
    }

    fn list<'a>(
        &'a self,
        _ctx: &'a Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<nim_chat::Tool>>> + Send + 'a>> {
        Box::pin(async move { Ok(vec![ToolErased::to_chat_tool(&WebSearchTool)?]) })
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
                other => Err(nim_error::Diagnostic::message(format!("tool `{other}` not found"))),
            }
        })
    }
}

pub struct WebSearchTool;

impl Tool for WebSearchTool {
    type Error = nim_error::Diagnostic;
    type Args = nim_search::Query;

    fn name(&self) -> &str {
        "web_search"
    }

    fn description(&self) -> String {
        "Search the web for information using the `q` query. Use `search_tool` to find tools instead.".into()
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

    async fn call(&self, ctx: &Context, args: Self::Args) -> Result<nim_chat::ChatMessageContent, Self::Error> {
        let res = ctx.search(args).await?;

        Ok(nim_chat::ChatMessageContent::Parts(vec![
            nim_chat::ChatMessageContentPart::Json {
                json: serde_json::to_value(res.results.iter().take(10).collect::<Vec<_>>())?,
            },
        ]))
    }
}
