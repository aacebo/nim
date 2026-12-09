use crate::{Chat, ChatId, ChatService, MessageId};

#[derive(Debug, Default)]
pub struct ChatUpdate {
    pub summary: Option<String>,
    pub embedding: Option<Vec<f32>>,
    pub confidence: Option<f32>,
    pub salience: Option<f32>,
    pub strength: Option<f32>,
    pub last_analyzed_id: Option<MessageId>,
    pub last_analyzed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub last_message_id: Option<MessageId>,
    pub last_message_at: Option<chrono::DateTime<chrono::Utc>>,
}

impl<'a> ChatService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn update(&self, id: ChatId, value: ChatUpdate) -> nim_error::Result<Chat> {
        let mut row = self.storage.chats().find_by_id(id.into()).await?;

        if let Some(value) = value.summary {
            row.summary = Some(value);
        }

        if let Some(value) = value.embedding {
            row.embedding = Some(value.into());
        }

        if let Some(value) = value.confidence {
            row.confidence = value;
        }

        if let Some(value) = value.salience {
            row.salience = value;
        }

        if let Some(value) = value.strength {
            row.strength = value;
        }

        if let Some(value) = value.last_analyzed_id {
            row.last_analyzed_id = Some(value.into());
        }

        if let Some(value) = value.last_analyzed_at {
            row.last_analyzed_at = Some(value);
        }

        if let Some(value) = value.last_message_id {
            row.last_message_id = Some(value.into());
        }

        if let Some(value) = value.last_message_at {
            row.last_message_at = Some(value);
        }

        Ok(self.storage.chats().update(row).await?.into())
    }
}
