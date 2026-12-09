use nim_chat::ChatMessage;

use crate::{Message, MessageId, MessageService};

#[derive(Debug, Default)]
pub struct MessageUpdate {
    pub content: Option<ChatMessage>,
    pub summary: Option<String>,
    pub embedding: Option<Vec<f32>>,
    pub confidence: Option<f32>,
    pub salience: Option<f32>,
    pub strength: Option<f32>,
}

impl<'a> MessageService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn update(&self, id: MessageId, value: MessageUpdate) -> nim_error::Result<Message> {
        let mut row = self.storage.messages().find_by_id(id.into()).await?;

        if let Some(value) = value.content {
            row.content = serde_json::to_value(value)?;
        }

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

        self.storage.messages().update(row).await?.try_into()
    }
}
