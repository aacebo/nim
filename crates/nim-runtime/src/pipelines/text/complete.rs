use nim_ai::ModelId;
use nim_chat::{Chat, ChatAgentMessage, ChatMessageContent, ChatMessageRole, ChatSystemMessage, Response};

use crate::pipelines::text::TextPipelines;

#[derive(Debug, Clone)]
pub struct TextCompleteOptions {
    pub model: ModelId,
    pub chat: Chat,
    pub instructions: Option<Vec<String>>,
}

impl Default for TextCompleteOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id(nim_models::qwen2::QUANTIZED_MODEL).expect("built-in model ids are valid"),
            chat: Default::default(),
            instructions: None,
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn complete(&self, options: TextCompleteOptions) -> nim_error::Result<Response<ChatAgentMessage>> {
        let mut options = options;

        if let Some(instructions) = &options.instructions {
            let mut messages = vec![
                ChatSystemMessage {
                    role: ChatMessageRole::System,
                    name: None,
                    content: ChatMessageContent::String(instructions.join("\n")),
                    extra: Default::default(),
                }
                .into(),
            ];

            messages.extend(options.chat.messages);
            options.chat.messages = messages;
        }

        let ctx = self.context.load(&options.model).await?;
        nim_ai::tasks::complete(ctx.model(), options.chat).await
    }
}
