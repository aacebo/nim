use crate::{ArtifactId, MemoryId, MemoryService, MessageId, RecallId};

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
    pub async fn unlink_message(&self, memory_id: MemoryId, message_id: MessageId) -> nim_error::Result<()> {
        self.storage
            .memory_messages()
            .delete((memory_id.into(), message_id.into()))
            .await?;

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
