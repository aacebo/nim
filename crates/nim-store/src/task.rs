use crate::{Cursor, Page, PageResponse, types};

#[derive(Copy, Clone)]
pub struct TaskStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> TaskStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, id: uuid::Uuid) -> Result<types::TaskRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                version,
                name,
                source,
                status,
                created_at,
                updated_at,
                parent_id
            FROM tasks
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_model_id(&self, model_id: uuid::Uuid) -> Result<Vec<types::TaskRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT tasks.*
            FROM tasks
            JOIN models_tasks ON models_tasks.task_id = tasks.id
            WHERE models_tasks.model_id = $1
            "#,
        )
        .bind(model_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_artifact_id(&self, artifact_id: uuid::Uuid) -> Result<Vec<types::TaskRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT tasks.*
            FROM tasks
            JOIN artifacts_tasks ON artifacts_tasks.task_id = tasks.id
            WHERE artifacts_tasks.artifact_id = $1
            "#,
        )
        .bind(artifact_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_chat_id(&self, chat_id: uuid::Uuid) -> Result<Vec<types::TaskRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT tasks.*
            FROM tasks
            JOIN chats_tasks ON chats_tasks.task_id = tasks.id
            WHERE chats_tasks.chat_id = $1
            "#,
        )
        .bind(chat_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_message_id(&self, message_id: uuid::Uuid) -> Result<Vec<types::TaskRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT tasks.*
            FROM tasks
            JOIN messages_tasks ON messages_tasks.task_id = tasks.id
            WHERE messages_tasks.message_id = $1
            "#,
        )
        .bind(message_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::TaskRow) -> Result<types::TaskRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            INSERT INTO tasks (
                id,
                version,
                name,
                source,
                status,
                created_at,
                updated_at,
                parent_id
            )
            VALUES (
                $1,
                $2,
                $3,
                $4,
                $5,
                $6,
                $7,
                $8
            )
            RETURNING
                id,
                version,
                name,
                source,
                status,
                created_at,
                updated_at,
                parent_id
            "#,
        )
        .bind(value.id)
        .bind(value.version)
        .bind(value.name)
        .bind(value.source)
        .bind(value.status)
        .bind(value.created_at)
        .bind(value.updated_at)
        .bind(value.parent_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn update(&self, value: types::TaskRow) -> Result<types::TaskRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            UPDATE tasks
            SET
                version = version + 1,
                name = $2,
                source = $3,
                status = $4,
                updated_at = $5,
                parent_id = $7
            WHERE id = $1 AND version = $6
            RETURNING
                id,
                version,
                name,
                source,
                status,
                created_at,
                updated_at,
                parent_id
            "#,
        )
        .bind(value.id)
        .bind(value.name)
        .bind(value.source)
        .bind(value.status)
        .bind(chrono::Utc::now())
        .bind(value.version)
        .bind(value.parent_id)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: uuid::Uuid) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM tasks
            WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}

#[derive(Copy, Clone)]
pub struct TaskEventStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> TaskEventStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn count_by_task_id(&self, task_id: uuid::Uuid) -> Result<i64, sqlx::Error> {
        sqlx::query_scalar("SELECT COUNT(*) FROM task_events WHERE task_id = $1")
            .bind(task_id)
            .fetch_one(self.pool)
            .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_task_id(&self, task_id: uuid::Uuid) -> Result<Vec<types::TaskEventGroupRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            WITH ordered AS (
                SELECT id, name, created_at, LAG(name) OVER (ORDER BY created_at, id) AS previous
                FROM task_events WHERE task_id = $1
            ), grouped AS (
                SELECT *, SUM(CASE WHEN name LIKE 'nim.message.response.tool.%' OR name IS DISTINCT FROM previous THEN 1 ELSE 0 END)
                    OVER (ORDER BY created_at, id) AS group_id
                FROM ordered
            )
            SELECT name, (ARRAY_AGG(id ORDER BY created_at, id))[1] AS first_id,
                (ARRAY_AGG(id ORDER BY created_at DESC, id DESC))[1] AS last_id,
                COUNT(*) AS count, MIN(created_at) AS created_at
            FROM grouped GROUP BY group_id, name ORDER BY group_id
            "#,
        )
        .bind(task_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_group(
        &self,
        task_id: uuid::Uuid,
        first: uuid::Uuid,
        last: uuid::Uuid,
        page: Page,
    ) -> Result<PageResponse<types::TaskEventRow>, sqlx::Error> {
        let data: Vec<types::TaskEventRow> = sqlx::query_as(
            r#"
            SELECT event.id, event.task_id, event.name, event.content, event.created_at
            FROM task_events AS event
            JOIN task_events AS first ON first.id = $2 AND first.task_id = $1
            JOIN task_events AS last ON last.id = $3 AND last.task_id = $1
            WHERE event.task_id = $1 AND (event.created_at, event.id) >= (first.created_at, first.id)
                AND (event.created_at, event.id) <= (last.created_at, last.id)
                AND ($4::timestamptz IS NULL OR ($7 AND (event.created_at, event.id) > ($4, $5::uuid))
                    OR (NOT $7 AND (event.created_at, event.id) < ($4, $5::uuid)))
            ORDER BY CASE WHEN $7 THEN event.created_at END ASC, CASE WHEN $7 THEN event.id END ASC,
                CASE WHEN NOT $7 THEN event.created_at END DESC, CASE WHEN NOT $7 THEN event.id END DESC
            LIMIT $6
            "#,
        )
        .bind(task_id)
        .bind(first)
        .bind(last)
        .bind(page.cursor.map(|cursor| cursor.timestamp))
        .bind(page.cursor.map(|cursor| cursor.id))
        .bind(i64::try_from(page.limit).unwrap_or(i64::MAX))
        .bind(matches!(page.direction, crate::Direction::Asc))
        .fetch_all(self.pool)
        .await?;

        Ok(PageResponse {
            size: page.limit,
            next: data.last().filter(|_| data.len() == page.limit).map(|event| Cursor {
                id: event.id,
                timestamp: event.created_at,
            }),
            data,
        })
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::TaskEventRow) -> Result<types::TaskEventRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            INSERT INTO task_events (
                id,
                task_id,
                name,
                content,
                created_at
            )
            VALUES (
                $1,
                $2,
                $3,
                $4,
                $5
            )
            RETURNING
                id,
                task_id,
                name,
                content,
                created_at
            "#,
        )
        .bind(value.id)
        .bind(value.task_id)
        .bind(value.name)
        .bind(value.content)
        .bind(value.created_at)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, id: uuid::Uuid) -> Result<types::TaskEventRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                task_id,
                name,
                content,
                created_at
            FROM task_events
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_one(self.pool)
        .await
    }
}
