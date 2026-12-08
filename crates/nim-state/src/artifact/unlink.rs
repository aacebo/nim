use crate::{ArtifactId, ArtifactService, TaskId};

impl<'a> ArtifactService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn unlink_task(&self, artifact_id: ArtifactId, task_id: TaskId) -> nim_error::Result<()> {
        self.storage
            .artifact_tasks()
            .delete((artifact_id.into(), task_id.into()))
            .await?;

        Ok(())
    }
}
