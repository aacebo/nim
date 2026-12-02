use nim_chat::*;
use nim_error::Diagnostic;

use crate::{ChatContext, ModelContext};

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

    fn on_tool_call(&self, _ctx: &ChatContext, _call: &ToolCall) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_response(
        &self,
        _ctx: &ChatContext,
        _call: &ToolCall,
        _result: &nim_error::Result<ChatMessageContent>,
    ) -> impl Future<Output = nim_error::Result<()>> + Send {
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

    fn on_tool_call<'a>(
        &'a self,
        _ctx: &'a ChatContext,
        _call: &'a ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_response<'a>(
        &'a self,
        _ctx: &'a ChatContext,
        _call: &'a ToolCall,
        _result: &'a nim_error::Result<ChatMessageContent>,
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

    fn on_tool_call<'a>(
        &'a self,
        ctx: &'a ChatContext,
        call: &'a ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_tool_call(self, ctx, call).await })
    }

    fn on_tool_response<'a>(
        &'a self,
        ctx: &'a ChatContext,
        call: &'a ToolCall,
        result: &'a nim_error::Result<ChatMessageContent>,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_tool_response(self, ctx, call, result).await })
    }
}

type AdapterFuture = std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send>>;
type OnLoad = dyn Fn(ModelContext) -> AdapterFuture + Send + Sync;
type OnCall = dyn Fn(ModelContext) -> AdapterFuture + Send + Sync;
type OnError = dyn Fn(ModelContext, std::sync::Arc<Diagnostic>) -> AdapterFuture + Send + Sync;
type OnToolCall = dyn Fn(ChatContext, ToolCall) -> AdapterFuture + Send + Sync;
type OnToolResponse = dyn Fn(ChatContext, ToolCall, nim_error::Result<ChatMessageContent>) -> AdapterFuture + Send + Sync;

#[derive(Default, Clone)]
pub struct CustomAdapter {
    on_load: Option<std::sync::Arc<OnLoad>>,
    on_call: Option<std::sync::Arc<OnCall>>,
    on_error: Option<std::sync::Arc<OnError>>,
    on_tool_call: Option<std::sync::Arc<OnToolCall>>,
    on_tool_response: Option<std::sync::Arc<OnToolResponse>>,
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

    pub fn on_tool_call<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ChatContext, ToolCall) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_tool_call = Some(std::sync::Arc::new(move |ctx, value| Box::pin(callback(ctx, value))));
        self
    }

    pub fn on_tool_response<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(ChatContext, ToolCall, nim_error::Result<ChatMessageContent>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = nim_error::Result<()>> + Send + 'static,
    {
        self.on_tool_response = Some(std::sync::Arc::new(move |ctx, call, result| {
            Box::pin(callback(ctx, call, result))
        }));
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

    async fn on_tool_call(&self, ctx: &ChatContext, value: &ToolCall) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_tool_call {
            callback(ctx.clone(), value.clone()).await?;
        }

        Ok(())
    }

    async fn on_tool_response(
        &self,
        ctx: &ChatContext,
        call: &ToolCall,
        result: &nim_error::Result<ChatMessageContent>,
    ) -> nim_error::Result<()> {
        if let Some(callback) = &self.on_tool_response {
            callback(ctx.clone(), call.clone(), result.clone()).await?;
        }

        Ok(())
    }
}
