use dom_smoothie::*;

use crate::{Context, Tool};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct WebFetchToolParams {
    pub url: url::Url,
    pub headers: std::collections::BTreeMap<String, String>,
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
        let content = res.text().await?;
        let mut readability = Readability::new(
            content,
            Some(args.url.as_str()),
            Some(Config {
                text_mode: TextMode::Markdown,
                max_elements_to_parse: 100_000,
                ..Default::default()
            }),
        )?;

        let article = readability.parse()?;
        Ok(nim_chat::ChatMessageContent::Parts(vec![
            nim_chat::ChatMessageContentPart::Json {
                json: serde_json::json!({
                    "title": &article.title,
                    "author": &article.byline,
                    "content": article.text_content.to_string(),
                    "summary": &article.excerpt,
                    "website": &article.site_name,
                    "language": &article.lang,
                    "published_at": &article.published_time,
                    "modified_at": &article.modified_time,
                }),
            },
        ]))
    }
}
