use crate::{Page, PageResponse, TaskEvent, TaskEventEntry, TaskEventId, TaskId, TaskService};

impl<'a> TaskService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn count_events(&self, task_id: TaskId) -> nim_error::Result<i64> {
        Ok(self.storage.task_events().count_by_task_id(task_id.into()).await?)
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_events(&self, task_id: TaskId) -> nim_error::Result<Vec<TaskEventEntry>> {
        let rows = self.storage.task_events().find_by_task_id(task_id.into()).await?;

        Ok(rows
            .into_iter()
            .map(|row| {
                if row.count == 1 {
                    TaskEventEntry::Event {
                        id: row.first_id.into(),
                        name: row.name,
                        created_at: row.created_at,
                    }
                } else {
                    TaskEventEntry::Group {
                        name: row.name,
                        first_id: row.first_id.into(),
                        last_id: row.last_id.into(),
                        count: row.count,
                        created_at: row.created_at,
                    }
                }
            })
            .collect())
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_event_group(
        &self,
        task_id: TaskId,
        first: TaskEventId,
        last: TaskEventId,
        page: Page,
    ) -> nim_error::Result<PageResponse<TaskEvent>> {
        let rows = self
            .storage
            .task_events()
            .find_group(task_id.into(), first.into(), last.into(), page)
            .await?;
        Ok(rows.try_into()?)
    }
}
