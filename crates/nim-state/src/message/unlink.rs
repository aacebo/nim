use crate::{MessageId, MessageService, TaskId};

impl<'a> MessageService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn unlink_task(&self, message_id: MessageId, task_id: TaskId) -> nim_error::Result<()> {
        self.storage
            .message_tasks()
            .delete((message_id.into(), task_id.into()))
            .await?;

        Ok(())
    }
}
