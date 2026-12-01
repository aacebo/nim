use std::sync::Mutex;

use nim_chat::*;
use nim_error::Diagnostic;

use crate::Context;

pub trait Adapter: Send + Sync {
    fn on_load(&self, _ctx: &Context) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_call(&self, _ctx: &Context) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_error(&self, _ctx: &Context, _error: &Diagnostic) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_message(&self, _ctx: &Context, _message: &ChatMessage) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_user_message(&self, _ctx: &Context, _message: &ChatUserMessage) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_agent_message(
        &self,
        _ctx: &Context,
        _message: &ChatAgentMessage,
    ) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_message(&self, _ctx: &Context, _message: &ChatToolMessage) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_call(&self, _ctx: &Context, _call: &ToolCall) -> impl Future<Output = nim_error::Result<()>> + Send {
        Box::pin(async { Ok(()) })
    }
}

#[doc(hidden)]
pub trait AdapterErased: Send + Sync {
    fn on_load<'a>(&'a self, _ctx: &'a Context) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_call<'a>(&'a self, _ctx: &'a Context) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_error<'a>(
        &'a self,
        _ctx: &'a Context,
        _error: &'a Diagnostic,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_message<'a>(
        &'a self,
        _ctx: &'a Context,
        _message: &'a ChatMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_user_message<'a>(
        &'a self,
        _ctx: &'a Context,
        _message: &'a ChatUserMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_agent_message<'a>(
        &'a self,
        _ctx: &'a Context,
        _message: &'a ChatAgentMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_message<'a>(
        &'a self,
        _ctx: &'a Context,
        _message: &'a ChatToolMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }

    fn on_tool_call<'a>(
        &'a self,
        _ctx: &'a Context,
        _call: &'a ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { Ok(()) })
    }
}

impl<T: Adapter> AdapterErased for T {
    fn on_load<'a>(&'a self, ctx: &'a Context) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_load(self, ctx).await })
    }

    fn on_call<'a>(&'a self, ctx: &'a Context) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_call(self, ctx).await })
    }

    fn on_error<'a>(
        &'a self,
        ctx: &'a Context,
        error: &'a Diagnostic,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_error(self, ctx, error).await })
    }

    fn on_message<'a>(
        &'a self,
        ctx: &'a Context,
        message: &'a ChatMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_message(self, ctx, message).await })
    }

    fn on_user_message<'a>(
        &'a self,
        ctx: &'a Context,
        message: &'a ChatUserMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_user_message(self, ctx, message).await })
    }

    fn on_agent_message<'a>(
        &'a self,
        ctx: &'a Context,
        message: &'a ChatAgentMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_agent_message(self, ctx, message).await })
    }

    fn on_tool_message<'a>(
        &'a self,
        ctx: &'a Context,
        message: &'a ChatToolMessage,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_tool_message(self, ctx, message).await })
    }

    fn on_tool_call<'a>(
        &'a self,
        ctx: &'a Context,
        call: &'a ToolCall,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<()>> + Send + 'a>> {
        Box::pin(async { T::on_tool_call(self, ctx, call).await })
    }
}

#[doc(hidden)]
#[derive(Default)]
pub struct AdapterRegistry {
    entries: Mutex<Vec<std::sync::Arc<dyn AdapterErased>>>,
}

impl AdapterRegistry {
    pub fn register<T: Adapter + 'static>(&mut self, adapter: T) -> nim_error::Result<()> {
        let Ok(mut entries) = self.entries.lock() else {
            return Err(nim_error::Diagnostic::message(
                "could not aquire write lock for adapter registry",
            ));
        };

        entries.push(std::sync::Arc::new(adapter));
        Ok(())
    }

    pub async fn for_each<F>(&self, f: F) -> nim_error::Result<()>
    where
        F: AsyncFn(&dyn AdapterErased) -> nim_error::Result<()>,
    {
        let entries = {
            let Ok(entries) = self.entries.lock() else {
                return Err(nim_error::Diagnostic::message(
                    "could not aquire write lock for adapter registry",
                ));
            };

            entries.clone()
        };

        for entry in entries.iter() {
            f(entry.as_ref()).await?;
        }

        Ok(())
    }

    pub async fn notify_load(&self, ctx: &Context<'_>) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_load(ctx).await).await
    }
}
