use crate::{ArtifactId, ArtifactService, ArtifactTask, TaskId};

impl<'a> ArtifactService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn link_task(&self, artifact_id: ArtifactId, task_id: TaskId) -> nim_error::Result<ArtifactTask> {
        let row = self
            .storage
            .artifact_tasks()
            .create(nim_store::ArtifactTaskRow {
                artifact_id: artifact_id.into(),
                task_id: task_id.into(),
                created_at: chrono::Utc::now(),
            })
            .await?;

        Ok(row.into())
    }
}
