use std::sync::Mutex;

use nim_chat::{ChatAgentMessage, ChatMessage, ChatToolMessage, ChatUserMessage, ToolCall};
use nim_error::Diagnostic;

use crate::{Adapter, AdapterErased, ModelContext};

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

    pub async fn notify_load(&self, ctx: &ModelContext<'_>) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_load(ctx).await).await
    }

    pub async fn notify_call(&self, ctx: &ModelContext<'_>) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_call(ctx).await).await
    }

    pub async fn notify_error(&self, ctx: &ModelContext<'_>, error: &Diagnostic) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_error(ctx, error).await).await
    }

    pub async fn notify_message(&self, ctx: &ModelContext<'_>, message: &ChatMessage) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_message(ctx, message).await).await
    }

    pub async fn notify_user_message(&self, ctx: &ModelContext<'_>, message: &ChatUserMessage) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_user_message(ctx, message).await)
            .await
    }

    pub async fn notify_agent_message(&self, ctx: &ModelContext<'_>, message: &ChatAgentMessage) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_agent_message(ctx, message).await)
            .await
    }

    pub async fn notify_tool_message(&self, ctx: &ModelContext<'_>, message: &ChatToolMessage) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_tool_message(ctx, message).await)
            .await
    }

    pub async fn notify_tool_call(&self, ctx: &ModelContext<'_>, call: &ToolCall) -> nim_error::Result<()> {
        self.for_each(async |adapter| adapter.on_tool_call(ctx, call).await).await
    }
}
