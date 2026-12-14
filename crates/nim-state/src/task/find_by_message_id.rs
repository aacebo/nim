use crate::{MessageId, Page, PageResponse, Task, TaskService};

impl<'a> TaskService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn find_by_message_id(&self, message_id: MessageId, page: Page) -> nim_error::Result<PageResponse<Task>> {
        let rows = self.storage.tasks().find_by_message_id(message_id.into(), page).await?;
        rows.try_into()
    }
}
