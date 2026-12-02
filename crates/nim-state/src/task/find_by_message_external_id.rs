use crate::{MessageId, Task, TaskService};

impl<'a> TaskService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn find_by_message_external_id(&self, message_id: MessageId, external_id: &str) -> nim_error::Result<Option<Task>> {
        let link = self
            .storage
            .message_tasks()
            .find_by_external_id(message_id.into(), external_id)
            .await?;

        match link {
            Some(link) => Ok(Some(self.find_by_id(link.task_id.into()).await?)),
            None => Ok(None),
        }
    }
}
