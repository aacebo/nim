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

    fn on_error(&self, _ctx: &ModelContext, _error: &Diagnostic) -> impl Future<Output = nim_error::Result<()>> + Send {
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
        _error: &'a Diagnostic,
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
        error: &'a Diagnostic,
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
