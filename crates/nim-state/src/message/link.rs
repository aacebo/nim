use crate::{MessageId, MessageService, MessageTask, TaskId};

impl<'a> MessageService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn link_task(
        &self,
        message_id: MessageId,
        task_id: TaskId,
        external_id: Option<String>,
    ) -> nim_error::Result<MessageTask> {
        let row = self
            .storage
            .message_tasks()
            .create(nim_store::MessageTaskRow {
                message_id: message_id.into(),
                task_id: task_id.into(),
                external_id,
                created_at: chrono::Utc::now(),
            })
            .await?;

        Ok(row.into())
    }
}
