use crate::{Context, Tool};

pub struct DateTime;

impl Tool for DateTime {
    type Error = nim_error::Diagnostic;
    type Args = serde_json::Value;

    fn name(&self) -> &'static str {
        "date_time"
    }

    fn description(&self) -> String {
        "get the current UTC date/time".into()
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({})
    }

    async fn call(&self, _ctx: &Context, _args: Self::Args) -> Result<nim_chat::ChatMessageContent, Self::Error> {
        Ok(nim_chat::ChatMessageContent::String(chrono::Utc::now().to_string()))
    }
}
