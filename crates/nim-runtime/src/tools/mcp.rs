use crate::{Context, Tool};

pub struct Mcp;

impl Tool for Mcp {
    type Error = nim_error::Diagnostic;
    type Args = nim_search::Query;

    fn name(&self) -> &'static str {
        "mcp"
    }

    fn description(&self) -> String {
        "call an MCP tool".into()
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

    async fn call(&self, _ctx: &Context, _args: Self::Args) -> Result<nim_chat::ChatMessageContent, Self::Error> {
        todo!()
    }
}
