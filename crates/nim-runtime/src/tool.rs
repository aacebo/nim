use crate::Context;

pub trait Tool: Send + Sync {
    type Error: nim_error::IntoDiagnostic;
    type Args: for<'a> serde::Deserialize<'a> + Send;

    fn name(&self) -> &'static str;
    fn description(&self) -> String;
    fn parameters(&self) -> serde_json::Value;
    fn call(
        &self,
        ctx: &Context,
        args: Self::Args,
    ) -> impl Future<Output = Result<nim_chat::ChatMessageContent, Self::Error>> + Send;
}

pub trait ToolProvider: Send + Sync {
    type Error: nim_error::IntoDiagnostic;

    fn list<'a>(
        &'a self,
        ctx: &'a Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<nim_chat::Tool>, Self::Error>> + Send + 'a>>;

    fn call<'a>(
        &'a self,
        ctx: &'a Context,
        call: nim_chat::ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<nim_chat::ChatMessageContent, Self::Error>> + Send + 'a>>;
}

#[doc(hidden)]
#[allow(unused)]
pub trait ToolErased: Send + Sync {
    fn description(&self) -> String;
    fn parameters(&self) -> serde_json::Value;
    fn call<'a>(
        &'a self,
        ctx: &'a Context,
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
        ctx: &'a Context,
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
