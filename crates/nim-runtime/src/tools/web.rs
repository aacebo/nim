use nim_search::Search;

use crate::{Context, Tool, ToolErased, ToolProvider};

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

pub struct WebSearchTool;

impl Tool for WebSearchTool {
    type Error = nim_error::Diagnostic;
    type Args = nim_search::Query;

    fn name(&self) -> &str {
        "web_search"
    }

    fn description(&self) -> String {
        "Search the web for information using the `q` query.".into()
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
                json: serde_json::to_value(
                    res.results
                        .iter()
                        .take(5)
                        .map(|v| {
                            serde_json::json!({
                                "title": &v.title,
                                "url": &v.url,
                                "content": &&v.content,
                            })
                        })
                        .collect::<Vec<_>>(),
                )?,
            },
        ]))
    }
}

pub struct WebFetchTool;

impl Tool for WebFetchTool {
    type Error = nim_error::Diagnostic;
    type Args = WebFetchToolParams;

    fn name(&self) -> &str {
        "web_fetch"
    }

    fn description(&self) -> String {
        "Fetch a given url.".into()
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
        let mut headers = reqwest::header::HeaderMap::new();

        for (key, value) in &args.headers {
            headers.insert(reqwest::header::HeaderName::from_bytes(key.as_bytes())?, value.parse()?);
        }

        let res = ctx.http().get(args.url.as_str()).headers(headers).send().await?;
        let res = res.error_for_status()?;
        Ok(nim_chat::ChatMessageContent::String(res.text().await?))
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct WebFetchToolParams {
    pub url: url::Url,
    pub headers: std::collections::BTreeMap<String, String>,
}
