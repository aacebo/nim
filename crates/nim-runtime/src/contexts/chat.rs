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

    pub async fn call(&self, call: &ToolCall) -> nim_error::Result<ChatMessageContent> {
        self.notify_tool_call(call).await?;

        let provider = match self.tools.get(self, &call.name).await {
            Err(err) => {
                self.notify_tool_response(call, &Err(err.clone())).await?;
                return Err(err);
            }
            Ok(provider) => provider,
        };

        let out = async {
            let tool = provider.find(self, &call.name).await?;
            let schema = serde_json::Value::Object(tool.params);
            let validator = jsonschema::validator_for(&schema)
                .map_err(|error| nim_error::Diagnostic::message(format!("invalid schema for tool `{}`: {error}", call.name)))?;
            let args = serde_json::Value::Object(call.args.clone());
            let errors = validator
                .iter_errors(&args)
                .map(|error| error.to_string())
                .collect::<Vec<_>>();

            if !errors.is_empty() {
                return Err(nim_error::Diagnostic::message(format!(
                    "invalid arguments for tool `{}`: {}",
                    call.name,
                    errors.join("; ")
                )));
            }

            provider.call(self, call.clone()).await
        }
        .await;
        self.notify_tool_response(call, &out).await?;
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
