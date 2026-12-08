use crate::{ModelId, ModelService, TaskId};

impl<'a> ModelService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn unlink_task(&self, model_id: ModelId, task_id: TaskId) -> nim_error::Result<()> {
        self.storage.model_tasks().delete((model_id.into(), task_id.into())).await?;

        Ok(())
    }
}
