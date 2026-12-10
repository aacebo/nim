use crate::{Context, Tool};

pub struct WebSearch {
    client: std::sync::Arc<dyn nim_search::Search>,
}

impl WebSearch {
    pub fn new(client: std::sync::Arc<dyn nim_search::Search>) -> Self {
        Self { client }
    }
}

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

    async fn call(&self, _ctx: &Context, args: Self::Args) -> Result<nim_chat::ChatMessageContent, Self::Error> {
        let res = self.client.search(args).await?;

        Ok(nim_chat::ChatMessageContent::Parts(vec![
            nim_chat::ChatMessageContentPart::Json {
                json: serde_json::to_value(&res.results.iter().take(10).collect::<Vec<_>>())?,
            },
        ]))
    }
}
