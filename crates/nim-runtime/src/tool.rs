use crate::Context;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct ToolQuery {
    pub text: String,
    pub namespace: Option<String>,

    #[serde(default = "defaults::limit")]
    pub limit: usize,
}

impl ToolQuery {
    pub fn new(text: impl std::fmt::Display) -> Self {
        Self {
            text: text.to_string(),
            namespace: None,
            limit: 3,
        }
    }

    pub fn namespace(mut self, namespace: impl std::fmt::Display) -> Self {
        self.namespace = Some(namespace.to_string());
        self
    }

    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToolMatch {
    pub score: f32,

    #[serde(flatten)]
    pub tool: nim_chat::Tool,
}

pub trait ToolProvider: Send + Sync {
    fn exists<'a>(
        &'a self,
        ctx: &'a Context,
        name: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<bool>> + Send + 'a>>;

    fn list<'a>(
        &'a self,
        _ctx: &'a Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<nim_chat::Tool>>> + Send + 'a>>;

    fn find<'a>(
        &'a self,
        ctx: &'a Context,
        name: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::Tool>> + Send + 'a>> {
        Box::pin(async move {
            self.list(ctx)
                .await?
                .into_iter()
                .find(|tool| tool.name == name)
                .ok_or_else(|| nim_error::Diagnostic::message(format!("tool `{name}` not found")))
        })
    }

    fn call<'a>(
        &'a self,
        ctx: &'a Context,
        call: nim_chat::ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>>;
}

pub trait Tool: Send + Sync {
    type Error: nim_error::IntoDiagnostic;
    type Args: for<'a> serde::Deserialize<'a> + Send;

    fn name(&self) -> &str;
    fn description(&self) -> String;
    fn parameters(&self) -> serde_json::Value;
    fn call(
        &self,
        ctx: &Context,
        args: Self::Args,
    ) -> impl Future<Output = Result<nim_chat::ChatMessageContent, Self::Error>> + Send;
}

#[doc(hidden)]
#[allow(unused)]
pub trait ToolErased: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> String;
    fn parameters(&self) -> serde_json::Value;
    fn call<'a>(
        &'a self,
        ctx: &'a Context,
        args: serde_json::Value,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContent>> + Send + 'a>>;

    fn to_chat_tool(&self) -> nim_error::Result<nim_chat::Tool> {
        Ok(nim_chat::Tool {
            name: self.name().to_string(),
            description: Some(self.description()),
            params: match self.parameters() {
                serde_json::Value::Object(v) => v,
                _ => return Err(nim_error::Diagnostic::message("tool parameter schemas must be an object")),
            },
        })
    }
}

impl<T: Tool> ToolErased for T {
    fn name(&self) -> &str {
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

mod defaults {
    pub fn limit() -> usize {
        5
    }
}
