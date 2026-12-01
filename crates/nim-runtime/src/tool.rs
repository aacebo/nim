use crate::ModelContext;

pub trait Tool: Send + Sync {
    type Error: nim_error::IntoDiagnostic;
    type Args: for<'a> serde::Deserialize<'a> + serde_valid::Validate + Send;

    fn name(&self) -> &'static str;
    fn description(&self) -> String;
    fn parameters(&self) -> serde_json::Value;
    fn call(
        &self,
        ctx: &ModelContext,
        args: Self::Args,
    ) -> impl Future<Output = Result<nim_chat::ChatMessageContent, Self::Error>> + Send;
}

#[doc(hidden)]
#[allow(unused)]
pub trait ToolErased: Send + Sync {
    fn description(&self) -> String;
    fn parameters(&self) -> serde_json::Value;
    fn call<'a>(
        &'a self,
        ctx: &'a ModelContext,
        args: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>>;
}

impl<T: Tool> ToolErased for T {
    fn description(&self) -> String {
        Tool::description(self)
    }

    fn parameters(&self) -> serde_json::Value {
        Tool::parameters(self)
    }

    fn call<'a>(
        &'a self,
        ctx: &'a ModelContext,
        args: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>> {
        Box::pin(async move {
            let args = serde_json::from_value(args)?;
            serde_valid::Validate::validate(&args)?;
            let out = T::call(self, ctx, args)
                .await
                .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
            Ok(out)
        })
    }
}
