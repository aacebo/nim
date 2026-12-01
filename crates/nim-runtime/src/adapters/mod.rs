mod erased;
mod registry;

pub use erased::*;
pub use registry::*;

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
