use crate::tools::{Tool, ToolContext};

#[doc(hidden)]
pub trait ToolAdapterErased: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> String;
    fn parameters(&self) -> serde_json::Value;
    fn call<'a>(
        &'a self,
        ctx: &'a ToolContext,
        args: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>>;
}

impl<T: Tool> ToolAdapterErased for T {
    fn name(&self) -> &'static str {
        Tool::name(self)
    }

    fn description(&self) -> String {
        Tool::description(self)
    }

    fn parameters(&self) -> serde_json::Value {
        Tool::parameters(self)
    }

    fn call<'a>(
        &'a self,
        ctx: &'a ToolContext,
        args: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>> {
        Box::pin(async move {
            let args = serde_json::from_value(args)?;
            let out = T::call(self, ctx, args)
                .await
                .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
            Ok(out)
        })
    }
}
