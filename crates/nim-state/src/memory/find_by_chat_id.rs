use crate::{ChatId, Memory, MemoryService};

impl<'a> MemoryService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn find_by_chat_id(&self, chat_id: ChatId) -> nim_error::Result<Vec<Memory>> {
        let rows = self.storage.memories().find_by_chat_id(chat_id.into()).await?;
        let mut memories = Vec::with_capacity(rows.len());

        for row in rows {
            memories.push(row.try_into()?);
        }

        Ok(memories)
    }
}
