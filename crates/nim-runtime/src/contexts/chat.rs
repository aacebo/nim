use nim_chat::*;

use crate::ModelContext;

#[derive(Clone)]
pub struct ChatContext {
    task_id: nim_state::TaskId,
    message_id: nim_state::MessageId,
    context: ModelContext,
}

impl ChatContext {
    pub fn from_context(task_id: nim_state::TaskId, message_id: nim_state::MessageId, context: ModelContext) -> Self {
        Self {
            task_id,
            message_id,
            context,
        }
    }

    pub fn task_id(&self) -> &nim_state::TaskId {
        &self.task_id
    }

    pub fn message_id(&self) -> &nim_state::MessageId {
        &self.message_id
    }

    pub async fn call(&self, tool_call: &ToolCall) -> nim_error::Result<ChatMessageContent> {
        self.notify_tool_call(tool_call).await?;

        let out = match self.tools.get(&tool_call.name) {
            Ok(tool) => tool.call(self, serde_json::Value::Object(tool_call.args.clone())).await,
            Err(error) => Err(error),
        };

        self.notify_tool_response(tool_call, &out).await?;
        out
    }
}

impl ChatContext {
    pub async fn notify_tool_call(&self, call: &ToolCall) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_tool_call(self, call).await)
            .await
    }

    pub async fn notify_tool_response(
        &self,
        call: &ToolCall,
        result: &nim_error::Result<ChatMessageContent>,
    ) -> nim_error::Result<()> {
        self.adapters
            .for_each(async |adapter| adapter.on_tool_response(self, call, result).await)
            .await
    }
}

impl std::ops::Deref for ChatContext {
    type Target = ModelContext;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
