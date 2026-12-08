use crate::{ModelId, ModelService, ModelTask, TaskId};

impl<'a> ModelService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn link_task(&self, model_id: ModelId, task_id: TaskId) -> nim_error::Result<ModelTask> {
        let row = self
            .storage
            .model_tasks()
            .create(nim_store::ModelTaskRow {
                model_id: model_id.into(),
                task_id: task_id.into(),
                created_at: chrono::Utc::now(),
            })
            .await?;

        Ok(row.into())
    }
}
