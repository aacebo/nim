use crate::{Cursor, Page, PageResponse, types};

#[derive(Copy, Clone)]
pub struct MessageStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MessageStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, id: uuid::Uuid) -> Result<types::MessageRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                chat_id,
                reply_to_id,
                version,
                content,
                context,
                COALESCE(message_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                COALESCE((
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
                    WHERE messages_artifacts.message_id = messages.id
                ), '[]'::jsonb) AS artifacts,
                COALESCE((
                    SELECT array_agg(
                        jsonb_build_object(
                            'id', tasks.id,
                            'name', tasks.name,
                            'source', tasks.source,
                            'status', tasks.status,
                            'external_id', messages_tasks.external_id,
                            'events', COALESCE((
                                SELECT jsonb_agg(jsonb_build_object(
                                    'id', task_events.id,
                                    'task_id', task_events.task_id,
                                    'name', task_events.name,
                                    'content', task_events.content,
                                    'created_at', task_events.created_at
                                ) ORDER BY task_events.created_at, task_events.id)
                                FROM task_events
                                WHERE task_events.task_id = tasks.id AND task_events.name LIKE 'nim.message.response.tool.%'
                            ), '[]'::jsonb),
                            'created_at', tasks.created_at,
                            'updated_at', tasks.updated_at
                        ) ORDER BY messages_tasks.created_at, tasks.id
                    )
                    FROM messages_tasks
                    JOIN tasks ON tasks.id = messages_tasks.task_id
                    WHERE messages_tasks.message_id = messages.id
                ), ARRAY[]::jsonb[]) AS tasks,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at
            FROM messages
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', message_annotations.id,
                        'content', message_annotations.content,
                        'spans', message_annotations.spans,
                        'confidence', message_annotations.confidence
                    ) ORDER BY message_annotations.created_at, message_annotations.id
                ) AS annotations
                FROM message_annotations
                WHERE message_annotations.message_id = messages.id
            ) AS message_annotation_partials ON TRUE
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_chat_id(&self, chat_id: uuid::Uuid, page: Page) -> Result<PageResponse<types::MessageRow>, sqlx::Error> {
        let (cursor_id, cursor_at) = page.cursor.map(|cursor| (cursor.id, cursor.timestamp)).unzip();
        let data: Vec<types::MessageRow> = sqlx::query_as(
            r#"
            SELECT
                id,
                chat_id,
                reply_to_id,
                version,
                content,
                context,
                COALESCE(message_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                COALESCE((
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
                    WHERE messages_artifacts.message_id = messages.id
                ), '[]'::jsonb) AS artifacts,
                COALESCE((
                    SELECT array_agg(
                        jsonb_build_object(
                            'id', tasks.id,
                            'name', tasks.name,
                            'source', tasks.source,
                            'status', tasks.status,
                            'external_id', messages_tasks.external_id,
                            'events', COALESCE((
                                SELECT jsonb_agg(jsonb_build_object(
                                    'id', task_events.id,
                                    'task_id', task_events.task_id,
                                    'name', task_events.name,
                                    'content', task_events.content,
                                    'created_at', task_events.created_at
                                ) ORDER BY task_events.created_at, task_events.id)
                                FROM task_events
                                WHERE task_events.task_id = tasks.id AND task_events.name LIKE 'nim.message.response.tool.%'
                            ), '[]'::jsonb),
                            'created_at', tasks.created_at,
                            'updated_at', tasks.updated_at
                        ) ORDER BY messages_tasks.created_at, tasks.id
                    )
                    FROM messages_tasks
                    JOIN tasks ON tasks.id = messages_tasks.task_id
                    WHERE messages_tasks.message_id = messages.id
                ), ARRAY[]::jsonb[]) AS tasks,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at
            FROM messages
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', message_annotations.id,
                        'content', message_annotations.content,
                        'spans', message_annotations.spans,
                        'confidence', message_annotations.confidence
                    ) ORDER BY message_annotations.created_at, message_annotations.id
                ) AS annotations
                FROM message_annotations
                WHERE message_annotations.message_id = messages.id
            ) AS message_annotation_partials ON TRUE
            WHERE chat_id = $1
            AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3::uuid))
            ORDER BY created_at DESC, id DESC
            LIMIT $4
            "#,
        )
        .bind(chat_id)
        .bind(cursor_at)
        .bind(cursor_id)
        .bind(i64::try_from(page.limit).unwrap_or(i64::MAX))
        .fetch_all(self.pool)
        .await?;

        Ok(PageResponse {
            size: page.limit,
            next: data.last().filter(|_| data.len() == page.limit).map(|v| Cursor {
                id: v.id,
                timestamp: v.created_at,
            }),
            data,
        })
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_last_message(&self, chat_id: uuid::Uuid) -> Result<Option<types::MessageRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                chat_id,
                reply_to_id,
                version,
                content,
                context,
                COALESCE(message_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                COALESCE((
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
                    WHERE messages_artifacts.message_id = messages.id
                ), '[]'::jsonb) AS artifacts,
                COALESCE((
                    SELECT array_agg(
                        jsonb_build_object(
                            'id', tasks.id,
                            'name', tasks.name,
                            'source', tasks.source,
                            'status', tasks.status,
                            'external_id', messages_tasks.external_id,
                            'events', COALESCE((
                                SELECT jsonb_agg(jsonb_build_object(
                                    'id', task_events.id,
                                    'task_id', task_events.task_id,
                                    'name', task_events.name,
                                    'content', task_events.content,
                                    'created_at', task_events.created_at
                                ) ORDER BY task_events.created_at, task_events.id)
                                FROM task_events
                                WHERE task_events.task_id = tasks.id AND task_events.name LIKE 'nim.message.response.tool.%'
                            ), '[]'::jsonb),
                            'created_at', tasks.created_at,
                            'updated_at', tasks.updated_at
                        ) ORDER BY messages_tasks.created_at, tasks.id
                    )
                    FROM messages_tasks
                    JOIN tasks ON tasks.id = messages_tasks.task_id
                    WHERE messages_tasks.message_id = messages.id
                ), ARRAY[]::jsonb[]) AS tasks,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at
            FROM messages
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', message_annotations.id,
                        'content', message_annotations.content,
                        'spans', message_annotations.spans,
                        'confidence', message_annotations.confidence
                    ) ORDER BY message_annotations.created_at, message_annotations.id
                ) AS annotations
                FROM message_annotations
                WHERE message_annotations.message_id = messages.id
            ) AS message_annotation_partials ON TRUE
            WHERE chat_id = $1
                AND content->>'role' <> 'tool'
                AND NOT (content->>'role' = 'agent' AND COALESCE(jsonb_array_length(content->'tool_calls'), 0) > 0)
            ORDER BY created_at DESC, id DESC
            LIMIT 1
            "#,
        )
        .bind(chat_id)
        .fetch_optional(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_reply_to_id(
        &self,
        reply_to_id: uuid::Uuid,
        page: Page,
    ) -> Result<PageResponse<types::MessageRow>, sqlx::Error> {
        let (cursor_id, cursor_at) = page.cursor.map(|cursor| (cursor.id, cursor.timestamp)).unzip();
        let data: Vec<types::MessageRow> = sqlx::query_as(
            r#"
            SELECT
                id,
                chat_id,
                reply_to_id,
                version,
                content,
                context,
                COALESCE(message_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                COALESCE((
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
                    WHERE messages_artifacts.message_id = messages.id
                ), '[]'::jsonb) AS artifacts,
                COALESCE((
                    SELECT array_agg(
                        jsonb_build_object(
                            'id', tasks.id,
                            'name', tasks.name,
                            'source', tasks.source,
                            'status', tasks.status,
                            'external_id', messages_tasks.external_id,
                            'events', COALESCE((
                                SELECT jsonb_agg(jsonb_build_object(
                                    'id', task_events.id,
                                    'task_id', task_events.task_id,
                                    'name', task_events.name,
                                    'content', task_events.content,
                                    'created_at', task_events.created_at
                                ) ORDER BY task_events.created_at, task_events.id)
                                FROM task_events
                                WHERE task_events.task_id = tasks.id AND task_events.name LIKE 'nim.message.response.tool.%'
                            ), '[]'::jsonb),
                            'created_at', tasks.created_at,
                            'updated_at', tasks.updated_at
                        ) ORDER BY messages_tasks.created_at, tasks.id
                    )
                    FROM messages_tasks
                    JOIN tasks ON tasks.id = messages_tasks.task_id
                    WHERE messages_tasks.message_id = messages.id
                ), ARRAY[]::jsonb[]) AS tasks,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at
            FROM messages
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', message_annotations.id,
                        'content', message_annotations.content,
                        'spans', message_annotations.spans,
                        'confidence', message_annotations.confidence
                    ) ORDER BY message_annotations.created_at, message_annotations.id
                ) AS annotations
                FROM message_annotations
                WHERE message_annotations.message_id = messages.id
            ) AS message_annotation_partials ON TRUE
            WHERE reply_to_id = $1
            AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3::uuid))
            ORDER BY created_at DESC, id DESC
            LIMIT $4
            "#,
        )
        .bind(reply_to_id)
        .bind(cursor_at)
        .bind(cursor_id)
        .bind(i64::try_from(page.limit).unwrap_or(i64::MAX))
        .fetch_all(self.pool)
        .await?;

        Ok(PageResponse {
            size: page.limit,
            next: data.last().filter(|_| data.len() == page.limit).map(|v| Cursor {
                id: v.id,
                timestamp: v.created_at,
            }),
            data,
        })
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_history(
        &self,
        chat_id: uuid::Uuid,
        id: uuid::Uuid,
        count: usize,
    ) -> Result<PageResponse<types::MessageRow>, sqlx::Error> {
        let message = self.find_by_id(id).await?;
        let mut data: Vec<types::MessageRow> = sqlx::query_as(
            r#"
            SELECT
                id,
                chat_id,
                reply_to_id,
                version,
                content,
                context,
                COALESCE(message_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                COALESCE((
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
                    WHERE messages_artifacts.message_id = messages.id
                ), '[]'::jsonb) AS artifacts,
                COALESCE((
                    SELECT array_agg(
                        jsonb_build_object(
                            'id', tasks.id,
                            'name', tasks.name,
                            'source', tasks.source,
                            'status', tasks.status,
                            'external_id', messages_tasks.external_id,
                            'events', COALESCE((
                                SELECT jsonb_agg(jsonb_build_object(
                                    'id', task_events.id,
                                    'task_id', task_events.task_id,
                                    'name', task_events.name,
                                    'content', task_events.content,
                                    'created_at', task_events.created_at
                                ) ORDER BY task_events.created_at, task_events.id)
                                FROM task_events
                                WHERE task_events.task_id = tasks.id AND task_events.name LIKE 'nim.message.response.tool.%'
                            ), '[]'::jsonb),
                            'created_at', tasks.created_at,
                            'updated_at', tasks.updated_at
                        ) ORDER BY messages_tasks.created_at, tasks.id
                    )
                    FROM messages_tasks
                    JOIN tasks ON tasks.id = messages_tasks.task_id
                    WHERE messages_tasks.message_id = messages.id
                ), ARRAY[]::jsonb[]) AS tasks,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at
            FROM messages
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', message_annotations.id,
                        'content', message_annotations.content,
                        'spans', message_annotations.spans,
                        'confidence', message_annotations.confidence
                    ) ORDER BY message_annotations.created_at, message_annotations.id
                ) AS annotations
                FROM message_annotations
                WHERE message_annotations.message_id = messages.id
            ) AS message_annotation_partials ON TRUE
            WHERE chat_id = $1
                AND (created_at, id) < ($3, $2::uuid)
            ORDER BY created_at DESC, id DESC
            LIMIT $4
            "#,
        )
        .bind(chat_id)
        .bind(message.id)
        .bind(message.created_at)
        .bind(i64::try_from(count).unwrap_or(i64::MAX))
        .fetch_all(self.pool)
        .await?;

        let next = data.last().filter(|_| data.len() == count).map(|value| Cursor {
            id: value.id,
            timestamp: value.created_at,
        });

        retain_complete_tool_calls(&mut data);

        Ok(PageResponse { size: count, next, data })
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MessageRow) -> Result<types::MessageRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            INSERT INTO messages (
                id,
                chat_id,
                reply_to_id,
                version,
                content,
                context,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at
            )
            VALUES (
                $1,
                $2,
                $3,
                $4,
                $5,
                $13,
                $6,
                $7,
                $8,
                $11,
                $12,
                $9,
                $10
            )
            RETURNING
                id,
                chat_id,
                reply_to_id,
                version,
                content,
                context,
                ARRAY[]::jsonb[] AS annotations,
                '[]'::jsonb AS artifacts,
                ARRAY[]::jsonb[] AS tasks,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at
            "#,
        )
        .bind(value.id)
        .bind(value.chat_id)
        .bind(value.reply_to_id)
        .bind(value.version)
        .bind(value.content)
        .bind(value.summary)
        .bind(value.embedding)
        .bind(value.confidence)
        .bind(value.created_at)
        .bind(value.updated_at)
        .bind(value.salience)
        .bind(value.strength)
        .bind(value.context)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn update(&self, value: types::MessageRow) -> Result<types::MessageRow, sqlx::Error> {
        let row: Option<types::MessageRow> = sqlx::query_as(
            r#"
            UPDATE messages
            SET
                version = version + 1,
                content = $2,
                summary = $3,
                embedding = $4,
                confidence = $5,
                salience = $8,
                strength = $9,
                updated_at = $6
            WHERE id = $1 AND version = $7
            RETURNING
                id,
                chat_id,
                reply_to_id,
                version,
                content,
                context,
                ARRAY[]::jsonb[] AS annotations,
                '[]'::jsonb AS artifacts,
                ARRAY[]::jsonb[] AS tasks,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at
            "#,
        )
        .bind(value.id)
        .bind(value.content)
        .bind(value.summary)
        .bind(value.embedding)
        .bind(value.confidence)
        .bind(chrono::Utc::now())
        .bind(value.version)
        .bind(value.salience)
        .bind(value.strength)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => self.find_by_id(row.id).await,
            None => self.find_by_id(value.id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: uuid::Uuid) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM messages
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
pub struct MessageAnnotationStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MessageAnnotationStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, message_id: uuid::Uuid, id: uuid::Uuid) -> Result<types::MessageAnnotationRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                version,
                message_id,
                content,
                spans,
                confidence,
                embedding,
                created_at,
                updated_at
            FROM message_annotations
            WHERE id = $1 AND message_id = $2
            "#,
        )
        .bind(id)
        .bind(message_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_message_id(&self, message_id: uuid::Uuid) -> Result<Vec<types::MessageAnnotationRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                version,
                message_id,
                content,
                spans,
                confidence,
                embedding,
                created_at,
                updated_at
            FROM message_annotations
            WHERE message_id = $1
            "#,
        )
        .bind(message_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_message_content(
        &self,
        message_id: uuid::Uuid,
        content: sqlx::types::JsonValue,
    ) -> Result<Option<types::MessageAnnotationRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT id, version, message_id, content, spans, confidence, embedding, created_at, updated_at
            FROM message_annotations
            WHERE message_id = $1 AND content = $2
            ORDER BY created_at, id
            LIMIT 1
            "#,
        )
        .bind(message_id)
        .bind(content)
        .fetch_optional(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MessageAnnotationRow) -> Result<types::MessageAnnotationRow, sqlx::Error> {
        sqlx::query_as(
            "INSERT INTO message_annotations (id, message_id, content, spans, confidence, embedding, created_at, updated_at, version) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id, version, message_id, content, spans, confidence, embedding, created_at, updated_at",
        )
        .bind(value.id)
        .bind(value.message_id)
        .bind(value.content)
        .bind(value.spans)
        .bind(value.confidence)
        .bind(value.embedding)
        .bind(value.created_at)
        .bind(value.updated_at)
        .bind(value.version)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn update(&self, value: types::MessageAnnotationRow) -> Result<types::MessageAnnotationRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            UPDATE message_annotations
            SET
                version = version + 1,
                content = $2,
                spans = $3,
                confidence = $4,
                embedding = $5,
                updated_at = $6
            WHERE id = $1 AND version = $7 AND message_id = $8
            RETURNING
                id,
                version,
                message_id,
                content,
                spans,
                confidence,
                embedding,
                created_at,
                updated_at
            "#,
        )
        .bind(value.id)
        .bind(value.content)
        .bind(value.spans)
        .bind(value.confidence)
        .bind(value.embedding)
        .bind(chrono::Utc::now())
        .bind(value.version)
        .bind(value.message_id)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.message_id, value.id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, message_id: uuid::Uuid, id: uuid::Uuid) -> Result<(), sqlx::Error> {
        let result = sqlx::query(
            r#"
            DELETE FROM message_annotations
            WHERE id = $1 AND message_id = $2
            "#,
        )
        .bind(id)
        .bind(message_id)
        .execute(self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }
}

#[derive(Copy, Clone)]
pub struct MessageArtifactsStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MessageArtifactsStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(
        &self,
        message_id: uuid::Uuid,
        artifact_id: uuid::Uuid,
    ) -> Result<types::MessageArtifactRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                message_id,
                artifact_id,
                created_at
            FROM messages_artifacts
            WHERE message_id = $1 AND artifact_id = $2
            "#,
        )
        .bind(message_id)
        .bind(artifact_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MessageArtifactRow) -> Result<types::MessageArtifactRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO messages_artifacts (
                message_id,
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
                message_id,
                artifact_id,
                created_at
            "#,
        )
        .bind(value.message_id)
        .bind(value.artifact_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.message_id, value.artifact_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM messages_artifacts
            WHERE message_id = $1 AND artifact_id = $2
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
pub struct MessageTasksStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MessageTasksStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, message_id: uuid::Uuid, task_id: uuid::Uuid) -> Result<types::MessageTaskRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                message_id,
                task_id,
                external_id,
                created_at
            FROM messages_tasks
            WHERE message_id = $1 AND task_id = $2
            "#,
        )
        .bind(message_id)
        .bind(task_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_external_id(
        &self,
        message_id: uuid::Uuid,
        external_id: &str,
    ) -> Result<Option<types::MessageTaskRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT message_id, task_id, external_id, created_at
            FROM messages_tasks
            WHERE message_id = $1 AND external_id = $2
            "#,
        )
        .bind(message_id)
        .bind(external_id)
        .fetch_optional(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MessageTaskRow) -> Result<types::MessageTaskRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO messages_tasks (
                message_id,
                task_id,
                external_id,
                created_at
            )
            VALUES (
                $1,
                $2,
                $3,
                $4
            )
            ON CONFLICT DO NOTHING
            RETURNING
                message_id,
                task_id,
                external_id,
                created_at
            "#,
        )
        .bind(value.message_id)
        .bind(value.task_id)
        .bind(value.external_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.message_id, value.task_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM messages_tasks
            WHERE message_id = $1 AND task_id = $2
            "#,
        )
        .bind(id.0)
        .bind(id.1)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}

fn retain_complete_tool_calls(messages: &mut Vec<types::MessageRow>) {
    let results = messages
        .iter()
        .filter_map(|message| {
            if message.content.get("role")?.as_str()? != "tool" {
                return None;
            }

            Some((
                message.reply_to_id,
                message.content.get("tool_call_id")?.as_str()?.to_string(),
            ))
        })
        .collect::<std::collections::HashSet<_>>();
    let mut calls = std::collections::HashSet::new();

    for message in messages.iter() {
        if message.content.get("role").and_then(serde_json::Value::as_str) != Some("agent") {
            continue;
        }

        let Some(tool_calls) = message.content.get("tool_calls").and_then(serde_json::Value::as_array) else {
            continue;
        };
        let ids = tool_calls
            .iter()
            .filter_map(|call| call.get("id").and_then(serde_json::Value::as_str))
            .collect::<Vec<_>>();

        if ids.len() == tool_calls.len()
            && ids
                .iter()
                .all(|id| results.contains(&(message.reply_to_id, (*id).to_string())))
        {
            calls.extend(ids.into_iter().map(|id| (message.reply_to_id, id.to_string())));
        }
    }

    messages.retain(
        |message| match message.content.get("role").and_then(serde_json::Value::as_str) {
            Some("tool") => message
                .content
                .get("tool_call_id")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|id| calls.contains(&(message.reply_to_id, id.to_string()))),
            Some("agent") => message
                .content
                .get("tool_calls")
                .and_then(serde_json::Value::as_array)
                .is_none_or(|values| {
                    values.iter().all(|call| {
                        call.get("id")
                            .and_then(serde_json::Value::as_str)
                            .is_some_and(|id| calls.contains(&(message.reply_to_id, id.to_string())))
                    })
                }),
            _ => true,
        },
    );
}
