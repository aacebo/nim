use crate::{Cursor, Page, PageResponse, types};

#[derive(Copy, Clone)]
pub struct ChatStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> ChatStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find(&self, page: Page) -> Result<PageResponse<types::ChatRow>, sqlx::Error> {
        let (cursor_id, cursor_at) = page.cursor.map(|cursor| (cursor.id, cursor.timestamp)).unzip();
        let data: Vec<types::ChatRow> = sqlx::query_as(
            r#"
            SELECT
                chats.id,
                chats.parent_id,
                chats.version,
                chats.summary,
                chats.embedding,
                chats.confidence,
                chats.salience,
                chats.strength,
                chats.last_analyzed_id,
                chats.last_analyzed_at,
                chats.last_message_id,
                chats.last_message_at,
                CASE WHEN last_message.id IS NULL THEN NULL ELSE jsonb_build_object(
                    'id', 'message_' || replace(last_message.id::text, '-', ''),
                    'content', last_message.content,
                    'artifacts', COALESCE((
                        SELECT jsonb_agg(
                            jsonb_build_object(
                                'id', 'artifact_' || replace(artifacts.id::text, '-', ''),
                                'name', artifacts.name,
                                'summary', artifacts.summary,
                                'confidence', artifacts.confidence,
                                'salience', artifacts.salience,
                                'strength', artifacts.strength,
                                'created_at', artifacts.created_at
                            ) || artifacts.content
                            ORDER BY messages_artifacts.created_at, artifacts.id
                        )
                        FROM messages_artifacts
                        JOIN artifacts ON artifacts.id = messages_artifacts.artifact_id
                        WHERE messages_artifacts.message_id = last_message.id
                    ), '[]'::jsonb),
                    'summary', last_message.summary,
                    'created_at', last_message.created_at,
                    'updated_at', last_message.updated_at
                ) END AS last_message,
                chats.created_at,
                chats.updated_at
            FROM chats
            LEFT JOIN messages AS last_message ON last_message.id = chats.last_message_id
            WHERE ($1::timestamptz IS NULL OR (COALESCE(chats.last_message_at, chats.created_at), chats.id) < ($1, $2::uuid))
            ORDER BY COALESCE(chats.last_message_at, chats.created_at) DESC, chats.id DESC
            LIMIT $3
            "#,
        )
        .bind(cursor_at)
        .bind(cursor_id)
        .bind(i64::try_from(page.limit).unwrap_or(i64::MAX))
        .fetch_all(self.pool)
        .await?;

        Ok(PageResponse {
            size: page.limit,
            next: data.last().filter(|_| data.len() == page.limit).map(|v| Cursor {
                id: v.id,
                timestamp: v.last_message_at.unwrap_or(v.created_at),
            }),
            data,
        })
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_latest(&self) -> Result<Option<types::ChatRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                chats.id,
                chats.parent_id,
                chats.version,
                chats.summary,
                chats.embedding,
                chats.confidence,
                chats.salience,
                chats.strength,
                chats.last_analyzed_id,
                chats.last_analyzed_at,
                chats.last_message_id,
                chats.last_message_at,
                CASE WHEN last_message.id IS NULL THEN NULL ELSE jsonb_build_object(
                    'id', 'message_' || replace(last_message.id::text, '-', ''),
                    'content', last_message.content,
                    'artifacts', COALESCE((
                        SELECT jsonb_agg(
                            jsonb_build_object(
                                'id', 'artifact_' || replace(artifacts.id::text, '-', ''),
                                'name', artifacts.name,
                                'summary', artifacts.summary,
                                'confidence', artifacts.confidence,
                                'salience', artifacts.salience,
                                'strength', artifacts.strength,
                                'created_at', artifacts.created_at
                            ) || artifacts.content
                            ORDER BY messages_artifacts.created_at, artifacts.id
                        )
                        FROM messages_artifacts
                        JOIN artifacts ON artifacts.id = messages_artifacts.artifact_id
                        WHERE messages_artifacts.message_id = last_message.id
                    ), '[]'::jsonb),
                    'summary', last_message.summary,
                    'created_at', last_message.created_at,
                    'updated_at', last_message.updated_at
                ) END AS last_message,
                chats.created_at,
                chats.updated_at
            FROM chats
            LEFT JOIN messages AS last_message ON last_message.id = chats.last_message_id
            ORDER BY COALESCE(chats.last_message_at, chats.created_at) DESC, chats.id DESC
            LIMIT 1
            "#,
        )
        .fetch_optional(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, id: uuid::Uuid) -> Result<types::ChatRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                chats.id,
                chats.parent_id,
                chats.version,
                chats.summary,
                chats.embedding,
                chats.confidence,
                chats.salience,
                chats.strength,
                chats.last_analyzed_id,
                chats.last_analyzed_at,
                chats.last_message_id,
                chats.last_message_at,
                CASE WHEN last_message.id IS NULL THEN NULL ELSE jsonb_build_object(
                    'id', 'message_' || replace(last_message.id::text, '-', ''),
                    'content', last_message.content,
                    'artifacts', COALESCE((
                        SELECT jsonb_agg(
                            jsonb_build_object(
                                'id', 'artifact_' || replace(artifacts.id::text, '-', ''),
                                'name', artifacts.name,
                                'summary', artifacts.summary,
                                'confidence', artifacts.confidence,
                                'salience', artifacts.salience,
                                'strength', artifacts.strength,
                                'created_at', artifacts.created_at
                            ) || artifacts.content
                            ORDER BY messages_artifacts.created_at, artifacts.id
                        )
                        FROM messages_artifacts
                        JOIN artifacts ON artifacts.id = messages_artifacts.artifact_id
                        WHERE messages_artifacts.message_id = last_message.id
                    ), '[]'::jsonb),
                    'summary', last_message.summary,
                    'created_at', last_message.created_at,
                    'updated_at', last_message.updated_at
                ) END AS last_message,
                chats.created_at,
                chats.updated_at
            FROM chats
            LEFT JOIN messages AS last_message ON last_message.id = chats.last_message_id
            WHERE chats.id = $1
            "#,
        )
        .bind(id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_entity_id(&self, entity_id: uuid::Uuid) -> Result<Vec<types::ChatRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT chats.*, NULL::jsonb AS last_message
            FROM chats
            JOIN chats_entities ON chats_entities.chat_id = chats.id
            WHERE chats_entities.entity_id = $1
            "#,
        )
        .bind(entity_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_artifact_id(&self, artifact_id: uuid::Uuid) -> Result<Vec<types::ChatRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT chats.*, NULL::jsonb AS last_message
            FROM chats
            JOIN chats_artifacts ON chats_artifacts.chat_id = chats.id
            WHERE chats_artifacts.artifact_id = $1
            "#,
        )
        .bind(artifact_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_memory_id(&self, memory_id: uuid::Uuid) -> Result<Vec<types::ChatRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT chats.*, NULL::jsonb AS last_message
            FROM chats
            JOIN memories_chats ON memories_chats.chat_id = chats.id
            WHERE memories_chats.memory_id = $1
            ORDER BY chats.confidence DESC, chats.created_at DESC
            "#,
        )
        .bind(memory_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::ChatRow) -> Result<types::ChatRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            INSERT INTO chats (
                id,
                parent_id,
                version,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                last_analyzed_id,
                last_analyzed_at,
                last_message_id,
                last_message_at,
                created_at,
                updated_at
            )
            VALUES (
                $1,
                $2,
                $3,
                $4,
                $5,
                $6,
                $13,
                $14,
                $7,
                $8,
                $9,
                $10,
                $11,
                $12
            )
            RETURNING
                id,
                parent_id,
                version,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                last_analyzed_id,
                last_analyzed_at,
                last_message_id,
                last_message_at,
                NULL::jsonb AS last_message,
                created_at,
                updated_at
            "#,
        )
        .bind(value.id)
        .bind(value.parent_id)
        .bind(value.version)
        .bind(value.summary)
        .bind(value.embedding)
        .bind(value.confidence)
        .bind(value.last_analyzed_id)
        .bind(value.last_analyzed_at)
        .bind(value.last_message_id)
        .bind(value.last_message_at)
        .bind(value.created_at)
        .bind(value.updated_at)
        .bind(value.salience)
        .bind(value.strength)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn update(&self, value: types::ChatRow) -> Result<types::ChatRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            UPDATE chats
            SET
                version = version + 1,
                summary = $2,
                embedding = $3,
                confidence = $4,
                salience = $11,
                strength = $12,
                last_analyzed_id = $5,
                last_analyzed_at = $6,
                last_message_id = $7,
                last_message_at = $8,
                updated_at = $9
            WHERE id = $1 AND version = $10
            RETURNING
                id,
                parent_id,
                version,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                last_analyzed_id,
                last_analyzed_at,
                last_message_id,
                last_message_at,
                NULL::jsonb AS last_message,
                created_at,
                updated_at
            "#,
        )
        .bind(value.id)
        .bind(value.summary)
        .bind(value.embedding)
        .bind(value.confidence)
        .bind(value.last_analyzed_id)
        .bind(value.last_analyzed_at)
        .bind(value.last_message_id)
        .bind(value.last_message_at)
        .bind(chrono::Utc::now())
        .bind(value.version)
        .bind(value.salience)
        .bind(value.strength)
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
            DELETE FROM chats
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
pub struct ChatEntitiesStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> ChatEntitiesStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, chat_id: uuid::Uuid, entity_id: uuid::Uuid) -> Result<types::ChatEntityRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                chat_id,
                entity_id,
                created_at
            FROM chats_entities
            WHERE chat_id = $1 AND entity_id = $2
            "#,
        )
        .bind(chat_id)
        .bind(entity_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::ChatEntityRow) -> Result<types::ChatEntityRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO chats_entities (
                chat_id,
                entity_id,
                created_at
            )
            VALUES (
                $1,
                $2,
                $3
            )
            ON CONFLICT DO NOTHING
            RETURNING
                chat_id,
                entity_id,
                created_at
            "#,
        )
        .bind(value.chat_id)
        .bind(value.entity_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.chat_id, value.entity_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM chats_entities
            WHERE chat_id = $1 AND entity_id = $2
            "#,
        )
        .bind(id.0)
        .bind(id.1)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}

#[derive(Copy, Clone)]
pub struct ChatArtifactsStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> ChatArtifactsStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, chat_id: uuid::Uuid, artifact_id: uuid::Uuid) -> Result<types::ChatArtifactRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                chat_id,
                artifact_id,
                created_at
            FROM chats_artifacts
            WHERE chat_id = $1 AND artifact_id = $2
            "#,
        )
        .bind(chat_id)
        .bind(artifact_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::ChatArtifactRow) -> Result<types::ChatArtifactRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO chats_artifacts (
                chat_id,
                artifact_id,
                created_at
            )
            VALUES (
                $1,
                $2,
                $3
            )
            ON CONFLICT DO NOTHING
            RETURNING
                chat_id,
                artifact_id,
                created_at
            "#,
        )
        .bind(value.chat_id)
        .bind(value.artifact_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.chat_id, value.artifact_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM chats_artifacts
            WHERE chat_id = $1 AND artifact_id = $2
            "#,
        )
        .bind(id.0)
        .bind(id.1)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}

#[derive(Copy, Clone)]
pub struct ChatTasksStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> ChatTasksStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, chat_id: uuid::Uuid, task_id: uuid::Uuid) -> Result<types::ChatTaskRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                chat_id,
                task_id,
                created_at
            FROM chats_tasks
            WHERE chat_id = $1 AND task_id = $2
            "#,
        )
        .bind(chat_id)
        .bind(task_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::ChatTaskRow) -> Result<types::ChatTaskRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO chats_tasks (
                chat_id,
                task_id,
                created_at
            )
            VALUES (
                $1,
                $2,
                $3
            )
            ON CONFLICT DO NOTHING
            RETURNING
                chat_id,
                task_id,
                created_at
            "#,
        )
        .bind(value.chat_id)
        .bind(value.task_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.chat_id, value.task_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM chats_tasks
            WHERE chat_id = $1 AND task_id = $2
            "#,
        )
        .bind(id.0)
        .bind(id.1)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}
