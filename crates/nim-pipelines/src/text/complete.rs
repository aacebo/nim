use nim_ai::models::ModelRef;
use nim_chat::{Chat, ChatAgentMessage, ChatMessageContent, ChatMessageRole, ChatSystemMessage, Response};

use crate::{TaskOptions, TaskSource, task_run, text::TextPipelines};

#[derive(Debug, Clone)]
pub struct TextCompleteOptions {
    pub model: ModelRef,
    pub chat: Chat,
    pub task: TaskOptions,
    pub instructions: Option<Vec<String>>,
}

impl Default for TextCompleteOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer(nim_models::qwen2::QUANTIZED_MODEL).expect("built-in model ids are valid"),
            chat: Default::default(),
            instructions: None,
            task: Default::default(),
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn complete(&self, options: TextCompleteOptions) -> nim_error::Result<Response<ChatAgentMessage>> {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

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

        let out = task_run!(self, "text_complete", &options, {
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_complete().ok_or_else(|| model.cannot("complete"))?;
            nim_ai::tasks::complete(capable, &model.context(), options.chat).await
        })?;

        Ok(out)
    }
}
