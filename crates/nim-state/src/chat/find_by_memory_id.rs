use crate::{Chat, ChatService, MemoryId};

impl<'a> ChatService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn find_by_memory_id(&self, memory_id: MemoryId) -> nim_error::Result<Vec<Chat>> {
        let rows = self.storage.chats().find_by_memory_id(memory_id.into()).await?;

        Ok(rows.into_iter().map(Into::into).collect())
    }
}
