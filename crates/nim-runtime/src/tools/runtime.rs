use std::{collections::BTreeMap, sync::Arc};

use crate::{
    Context,
    tools::{Tool, ToolAdapterErased, ToolContext},
};

#[derive(Default, Clone)]
pub struct ToolRuntime {
    tools: BTreeMap<&'static str, Arc<dyn ToolAdapterErased>>,
}

impl ToolRuntime {
    pub fn register<T: Tool + 'static>(&mut self, adapter: T) -> nim_error::Result<()> {
        if self.tools.contains_key(adapter.name()) {
            return Err(nim_error::Diagnostic::message(format!(
                "tool with name `{}` already registered",
                adapter.name()
            )));
        }

        self.tools.insert(adapter.name(), Arc::new(adapter));
        Ok(())
    }

    pub async fn call<T: serde::Serialize>(
        &self,
        ctx: &Context<'_>,
        name: &str,
        args: T,
    ) -> nim_error::Result<nim_chat::ChatMessageContent> {
        let Some(tool) = self.tools.get(name) else {
            return Err(nim_error::Diagnostic::message(format!(
                "tool with name `{}` not registered",
                name
            )));
        };

        let ctx = ToolContext::new(name, ctx);
        tool.call(&ctx, serde_json::to_value(args)?).await
    }
}
