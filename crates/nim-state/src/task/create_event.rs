use nim_store::TaskEventRow;

use crate::{TaskContent, TaskEvent, TaskId, TaskService};

impl<'a> TaskService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn create_event(
        &self,
        task_id: TaskId,
        name: impl Into<String> + std::fmt::Debug,
        content: TaskContent,
    ) -> nim_error::Result<TaskEvent> {
        let row = self
            .storage
            .task_events()
            .create(TaskEventRow {
                id: uuid::Uuid::now_v7(),
                task_id: task_id.into(),
                name: name.into(),
                content: serde_json::to_value(content)?,
                created_at: chrono::Utc::now(),
            })
            .await?;

        row.try_into()
    }
}
