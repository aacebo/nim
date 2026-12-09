use nim_store::ChatRow;

use crate::{Chat, ChatService};

impl<'a> ChatService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn create(&self) -> nim_error::Result<Chat> {
        let now = chrono::Utc::now();
        let row = self
            .storage
            .chats()
            .create(ChatRow {
                id: uuid::Uuid::now_v7(),
                parent_id: None,
                version: 0,
                summary: None,
                embedding: None,
                confidence: 0.0,
                salience: 0.0,
                strength: 0.0,
                last_analyzed_id: None,
                last_analyzed_at: None,
                last_message_id: None,
                last_message_at: None,
                last_message: None,
                created_at: now,
                updated_at: now,
            })
            .await?;

        Ok(row.into())
    }
}
