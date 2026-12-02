use nim_chat::*;
use nim_error::Diagnostic;

use crate::ModelContext;

pub trait Adapter: Send + Sync {
    fn on_load(&self, _ctx: &ModelContext) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_call(&self, _ctx: &ModelContext) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_error(
        &self,
        _ctx: &ModelContext,
        _error: &std::sync::Arc<Diagnostic>,
    ) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_message(&self, _ctx: &ModelContext, _message: &ChatMessage) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_user_message(
        &self,
        _ctx: &ModelContext,
        _message: &ChatUserMessage,
    ) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_agent_message(
        &self,
        _ctx: &ModelContext,
        _message: &ChatAgentMessage,
    ) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_message(
        &self,
        _ctx: &ModelContext,
        _message: &ChatToolMessage,
    ) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_call(&self, _ctx: &ModelContext, _call: &ToolCall) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }
}

#[doc(hidden)]
pub trait AdapterErased: Send + Sync {
    fn on_load<'a>(
        &'a self,
        _ctx: &'a ModelContext,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_call<'a>(
        &'a self,
        _ctx: &'a ModelContext,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_error<'a>(
        &'a self,
        _ctx: &'a ModelContext,
        _error: &'a std::sync::Arc<Diagnostic>,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_message<'a>(
        &'a self,
        _ctx: &'a ModelContext,
        _message: &'a ChatMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_user_message<'a>(
        &'a self,
        _ctx: &'a ModelContext,
        _message: &'a ChatUserMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_agent_message<'a>(
        &'a self,
        _ctx: &'a ModelContext,
        _message: &'a ChatAgentMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_message<'a>(
        &'a self,
        _ctx: &'a ModelContext,
        _message: &'a ChatToolMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_call<'a>(
        &'a self,
        _ctx: &'a ModelContext,
        _call: &'a ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }
}

impl<T: Adapter> AdapterErased for T {
    fn on_load<'a>(
        &'a self,
        ctx: &'a ModelContext,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_load(self, ctx).await })
    }

    fn on_call<'a>(
        &'a self,
        ctx: &'a ModelContext,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_call(self, ctx).await })
    }

    fn on_error<'a>(
        &'a self,
        ctx: &'a ModelContext,
        error: &'a std::sync::Arc<Diagnostic>,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_error(self, ctx, error).await })
    }

    fn on_message<'a>(
        &'a self,
        ctx: &'a ModelContext,
        message: &'a ChatMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_message(self, ctx, message).await })
    }

    fn on_user_message<'a>(
        &'a self,
        ctx: &'a ModelContext,
        message: &'a ChatUserMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_user_message(self, ctx, message).await })
    }

    fn on_agent_message<'a>(
        &'a self,
        ctx: &'a ModelContext,
        message: &'a ChatAgentMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_agent_message(self, ctx, message).await })
    }

    fn on_tool_message<'a>(
        &'a self,
        ctx: &'a ModelContext,
        message: &'a ChatToolMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_tool_message(self, ctx, message).await })
    }

    fn on_tool_call<'a>(
        &'a self,
        ctx: &'a ModelContext,
        call: &'a ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_tool_call(self, ctx, call).await })
    }
}

type AdapterFuture = std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send>>;
type OnLoad = dyn Fn(ModelContext) -> AdapterFuture + Send + Sync;
type OnCall = dyn Fn(ModelContext) -> AdapterFuture + Send + Sync;
type OnError = dyn Fn(ModelContext, std::sync::Arc<Diagnostic>) -> AdapterFuture + Send + Sync;
type OnMessage = dyn Fn(ModelContext, ChatMessage) -> AdapterFuture + Send + Sync;
type OnUserMessage = dyn Fn(ModelContext, ChatUserMessage) -> AdapterFuture + Send + Sync;
type OnAgentMessage = dyn Fn(ModelContext, ChatAgentMessage) -> AdapterFuture + Send + Sync;
type OnToolMessage = dyn Fn(ModelContext, ChatToolMessage) -> AdapterFuture + Send + Sync;
type OnToolCall = dyn Fn(ModelContext, ToolCall) -> AdapterFuture + Send + Sync;

#[derive(Default, Clone)]
pub struct CustomAdapter {
    on_load: Option<std::sync::Arc<OnLoad>>,
    on_call: Option<std::sync::Arc<OnCall>>,
    on_error: Option<std::sync::Arc<OnError>>,
    on_message: Option<std::sync::Arc<OnMessage>>,
    on_user_message: Option<std::sync::Arc<OnUserMessage>>,
    on_agent_message: Option<std::sync::Arc<OnAgentMessage>>,
    on_tool_message: Option<std::sync::Arc<OnToolMessage>>,
    on_tool_call: Option<std::sync::Arc<OnToolCall>>,
}

impl CustomAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_load<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ModelContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_load = Some(std::sync::Arc::new(move |ctx| Box::pin(callback(ctx))));
        self
    }

    pub fn on_call<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ModelContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_call = Some(std::sync::Arc::new(move |ctx| Box::pin(callback(ctx))));
        self
    }

    pub fn on_error<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ModelContext, std::sync::Arc<Diagnostic>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_error = Some(std::sync::Arc::new(move |ctx, value| Box::pin(callback(ctx, value))));
        self
    }

    pub fn on_message<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ModelContext, ChatMessage) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_message = Some(std::sync::Arc::new(move |ctx, value| Box::pin(callback(ctx, value))));
        self
    }

    pub fn on_user_message<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ModelContext, ChatUserMessage) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_user_message = Some(std::sync::Arc::new(move |ctx, value| Box::pin(callback(ctx, value))));
        self
    }

    pub fn on_agent_message<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ModelContext, ChatAgentMessage) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_agent_message = Some(std::sync::Arc::new(move |ctx, value| Box::pin(callback(ctx, value))));
        self
    }

    pub fn on_tool_message<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ModelContext, ChatToolMessage) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_tool_message = Some(std::sync::Arc::new(move |ctx, value| Box::pin(callback(ctx, value))));
        self
    }

    pub fn on_tool_call<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ModelContext, ToolCall) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_tool_call = Some(std::sync::Arc::new(move |ctx, value| Box::pin(callback(ctx, value))));
        self
    }
}

impl Adapter for CustomAdapter {
    async fn on_load(&self, ctx: &ModelContext) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_load {
            callback(ctx.clone()).await?;
        }

        Ok(())
    }

    async fn on_call(&self, ctx: &ModelContext) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_call {
            callback(ctx.clone()).await?;
        }

        Ok(())
    }

    async fn on_error(&self, ctx: &ModelContext, value: &std::sync::Arc<Diagnostic>) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_error {
            callback(ctx.clone(), value.clone()).await?;
        }

        Ok(())
    }

    async fn on_message(&self, ctx: &ModelContext, value: &ChatMessage) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_message {
            callback(ctx.clone(), value.clone()).await?;
        }

        Ok(())
    }

    async fn on_user_message(&self, ctx: &ModelContext, value: &ChatUserMessage) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_user_message {
            callback(ctx.clone(), value.clone()).await?;
        }

        Ok(())
    }

    async fn on_agent_message(&self, ctx: &ModelContext, value: &ChatAgentMessage) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_agent_message {
            callback(ctx.clone(), value.clone()).await?;
        }

        Ok(())
    }

    async fn on_tool_message(&self, ctx: &ModelContext, value: &ChatToolMessage) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_tool_message {
            callback(ctx.clone(), value.clone()).await?;
        }

        Ok(())
    }

    async fn on_tool_call(&self, ctx: &ModelContext, value: &ToolCall) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_tool_call {
            callback(ctx.clone(), value.clone()).await?;
        }

        ctx.signals().publish("nim.message.response.tool_call", value).await?;
        Ok(())
    }
}
