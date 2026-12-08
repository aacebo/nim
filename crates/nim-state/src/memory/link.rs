use crate::{ArtifactId, MemoryArtifact, MemoryId, MemoryMessage, MemoryRecall, MemoryService, MessageId, RecallId};

impl<'a> MemoryService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn link_artifact(&self, memory_id: MemoryId, artifact_id: ArtifactId) -> nim_error::Result<MemoryArtifact> {
        let row = self
            .storage
            .memory_artifacts()
            .create(nim_store::MemoryArtifactRow {
                memory_id: memory_id.into(),
                artifact_id: artifact_id.into(),
                created_at: chrono::Utc::now(),
            })
            .await?;

        Ok(row.into())
    }

    #[tracing::instrument(skip(self))]
    pub async fn link_message(&self, memory_id: MemoryId, message_id: MessageId) -> nim_error::Result<MemoryMessage> {
        let row = self
            .storage
            .memory_messages()
            .create(nim_store::MemoryMessageRow {
                memory_id: memory_id.into(),
                message_id: message_id.into(),
                created_at: chrono::Utc::now(),
            })
            .await?;

        Ok(row.into())
    }

    #[tracing::instrument(skip(self))]
    pub async fn link_recall(&self, memory_id: MemoryId, recall_id: RecallId, score: f32) -> nim_error::Result<MemoryRecall> {
        let row = self
            .storage
            .memory_recalls()
            .create(nim_store::MemoryRecallRow {
                memory_id: memory_id.into(),
                recall_id: recall_id.into(),
                score,
                created_at: chrono::Utc::now(),
            })
            .await?;

        Ok(row.into())
    }
}
