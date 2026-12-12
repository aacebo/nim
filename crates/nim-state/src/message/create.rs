use nim_chat::ChatMessage;
use nim_store::MessageRow;

use crate::{ArtifactId, ChatId, ContextAttribute, Message, MessageId, MessageService};

#[derive(Debug)]
pub struct MessageCreate {
    pub chat_id: ChatId,
    pub reply_to_id: Option<MessageId>,
    pub content: ChatMessage,
    pub context: Vec<ContextAttribute>,
    pub artifacts: Vec<ArtifactId>,
}

impl<'a> MessageService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: MessageCreate) -> nim_error::Result<Message> {
        let now = chrono::Utc::now();
        let row = self
            .storage
            .messages()
            .create(MessageRow {
                id: uuid::Uuid::now_v7(),
                chat_id: value.chat_id.into(),
                reply_to_id: value.reply_to_id.map(Into::into),
                version: 0,
                content: serde_json::to_value(&value.content)?,
                context: serde_json::to_value(value.context)?,
                annotations: Default::default(),
                artifacts: Default::default(),
                tasks: Default::default(),
                summary: None,
                embedding: None,
                confidence: 0.0,
                salience: 0.0,
                strength: 0.0,
                created_at: now,
                updated_at: now,
            })
            .await?;

        if value.content.content().is_some() {
            let mut chat = self.storage.chats().find_by_id(row.chat_id).await?;
            chat.last_message_id = Some(row.id);
            chat.last_message_at = Some(row.created_at);
            self.storage.chats().update(chat).await?;
        }

        for artifact_id in &value.artifacts {
            self.storage
                .message_artifacts()
                .create(nim_store::MessageArtifactRow {
                    message_id: row.id,
                    artifact_id: (*artifact_id).into(),
                    created_at: now,
                })
                .await?;
        }

        self.storage.messages().find_by_id(row.id).await?.try_into()
    }
}
