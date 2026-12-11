use nim_search::Search;

use crate::{Context, Tool};

pub struct WebSearch;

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
