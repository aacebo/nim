use crate::{ArtifactId, Page, PageResponse, Task, TaskService};

impl<'a> TaskService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn find_by_artifact_id(&self, artifact_id: ArtifactId, page: Page) -> nim_error::Result<PageResponse<Task>> {
        let rows = self.storage.tasks().find_by_artifact_id(artifact_id.into(), page).await?;
        rows.try_into()
    }
}
