mod erased;
mod registry;

pub use erased::*;
pub use registry::*;

use crate::ModelContext;

pub trait Tool: Send + Sync {
    type Error: nim_error::IntoDiagnostic;
    type Args: for<'a> serde::Deserialize<'a> + serde_valid::Validate;

    fn name(&self) -> &'static str;
    fn description(&self) -> String;
    fn parameters(&self) -> serde_json::Value;
    fn call(
        &self,
        ctx: &ModelContext,
        args: Self::Args,
    ) -> impl Future<Output = Result<nim_chat::ChatMessageContent, Self::Error>> + Send;
}
