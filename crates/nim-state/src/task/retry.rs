use nim_store::TaskRow;

use crate::{Direction, MessageId, Page, Source, Task, TaskId, TaskService, TaskStatus};

impl<'a> TaskService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn claim_message_retry(&self, response_id: MessageId, request_id: MessageId) -> nim_error::Result<Option<Task>> {
        let response = self.storage.messages().find_by_id(response_id.into()).await?;

        if response.reply_to_id != Some(request_id.into()) {
            return Ok(None);
        }

        let mut cursor = None;
        let latest = loop {
            let page = self
                .find_by_message_id(
                    response_id,
                    Page {
                        cursor,
                        limit: 100,
                        direction: Direction::Desc,
                    },
                )
                .await?;

            if let Some(task) = page.data.into_iter().find(|task| task.name == "nim.message.response") {
                break Some(task);
            }

            let Some(next) = page.next else {
                break None;
            };

            cursor = Some(next);
        };

        let Some(latest) = latest.filter(|task| matches!(task.status, TaskStatus::Error { .. })) else {
            return Ok(None);
        };

        let now = chrono::Utc::now();
        let row = self
            .storage
            .tasks()
            .create(TaskRow {
                id: uuid::Uuid::now_v7(),
                parent_id: None,
                version: 0,
                name: "nim.message.response".into(),
                source: serde_json::to_value(Source::System)?,
                status: serde_json::to_value(TaskStatus::Pending)?,
                events: serde_json::json!(0),
                created_at: now,
                updated_at: now,
            })
            .await?;

        let claim = self
            .storage
            .message_tasks()
            .create(nim_store::MessageTaskRow {
                message_id: response_id.into(),
                task_id: row.id,
                external_id: Some(format!("retry:{}", latest.id)),
                created_at: now,
            })
            .await;

        match claim {
            Ok(_) => {}
            Err(nim_store::Error::RowNotFound) => {
                self.storage.tasks().delete(row.id).await?;
                return Ok(None);
            }
            Err(error) => {
                self.storage.tasks().delete(row.id).await?;
                return Err(error.into());
            }
        }

        if let Err(error) = self
            .storage
            .message_tasks()
            .create(nim_store::MessageTaskRow {
                message_id: request_id.into(),
                task_id: row.id,
                external_id: None,
                created_at: now,
            })
            .await
        {
            self.storage.tasks().delete(row.id).await?;
            return Err(error.into());
        }

        Ok(Some(row.try_into()?))
    }

    #[tracing::instrument(skip(self))]
    pub async fn start_message_retry(&self, id: TaskId, started_at: chrono::DateTime<chrono::Utc>) -> nim_error::Result<bool> {
        let mut row = self.storage.tasks().find_by_id(id.into()).await?;
        let task: Task = row.clone().try_into()?;

        if matches!(task.status, TaskStatus::Started { .. }) {
            return Ok(true);
        }

        if !matches!(task.status, TaskStatus::Pending) {
            return Ok(false);
        }

        let status = TaskStatus::Started {
            output: None,
            started_at,
        };

        let expected = serde_json::to_value(status)?;
        row.status = expected.clone();
        let updated = self.storage.tasks().update(row).await?;
        Ok(updated.status == expected)
    }
}
