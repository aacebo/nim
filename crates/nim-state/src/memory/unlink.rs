use crate::{ArtifactId, ChatId, MemoryId, MemoryService, RecallId};

impl<'a> MemoryService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn unlink_artifact(&self, memory_id: MemoryId, artifact_id: ArtifactId) -> nim_error::Result<()> {
        self.storage
            .memory_artifacts()
            .delete((memory_id.into(), artifact_id.into()))
            .await?;

        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub async fn unlink_chat(&self, memory_id: MemoryId, chat_id: ChatId) -> nim_error::Result<()> {
        self.storage.memory_chats().delete((memory_id.into(), chat_id.into())).await?;

        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub async fn unlink_recall(&self, memory_id: MemoryId, recall_id: RecallId) -> nim_error::Result<()> {
        self.storage
            .memory_recalls()
            .delete((memory_id.into(), recall_id.into()))
            .await?;

        Ok(())
    }
}
