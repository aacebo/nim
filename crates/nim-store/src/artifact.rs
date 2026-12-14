use crate::{Cursor, Page, PageResponse, types};

#[derive(Copy, Clone)]
pub struct ArtifactStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> ArtifactStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, id: uuid::Uuid) -> Result<types::ArtifactRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                version,
                name,
                content,
                context,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                COALESCE(artifact_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                to_jsonb(ARRAY(
                    SELECT
                    jsonb_build_object(
                        'id', tasks.id, 'name', tasks.name, 'source', tasks.source, 'status', tasks.status,
                        'external_id', NULL, 'created_at', tasks.created_at, 'updated_at', tasks.updated_at,
                        'events', COALESCE((
                            SELECT jsonb_agg(
                                CASE WHEN summary.count = 1 THEN
                                    jsonb_build_object(
                                        'type', 'event', 'id', 'task_event_' || replace(summary.first_id::text, '-', ''),
                                        'name', summary.name, 'created_at', summary.created_at
                                    ) || CASE WHEN summary.name LIKE 'nim.message.response.tool.%' THEN
                                        jsonb_build_object('content', (SELECT content FROM task_events WHERE id = summary.first_id))
                                    ELSE '{}'::jsonb END
                                ELSE jsonb_build_object(
                                    'type', 'group', 'name', summary.name, 'count', summary.count,
                                    'first_id', 'task_event_' || replace(summary.first_id::text, '-', ''),
                                    'last_id', 'task_event_' || replace(summary.last_id::text, '-', ''),
                                    'created_at', summary.created_at
                                ) END ORDER BY summary.created_at, summary.first_id
                            ) FROM (
                                SELECT name, (array_agg(id ORDER BY created_at, id))[1] AS first_id,
                                    (array_agg(id ORDER BY created_at DESC, id DESC))[1] AS last_id,
                                    count(*) AS count, min(created_at) AS created_at
                                FROM (
                                    SELECT *, sum(CASE WHEN name LIKE 'nim.message.response.tool.%'
                                        OR name IS DISTINCT FROM previous THEN 1 ELSE 0 END)
                                        OVER (ORDER BY created_at, id) AS group_id
                                    FROM (
                                        SELECT id, name, created_at, lag(name) OVER (ORDER BY created_at, id) AS previous
                                        FROM task_events WHERE task_id = tasks.id
                                    ) ordered
                                ) grouped GROUP BY group_id, name
                            ) summary
                        ), '[]'::jsonb)
                    )
                    FROM artifacts_tasks link
                    JOIN tasks ON tasks.id = link.task_id
                    WHERE link.artifact_id = artifacts.id
                    ORDER BY tasks.created_at, tasks.id
                )) AS tasks,
                created_at,
                updated_at
            FROM artifacts
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', artifact_annotations.id,
                        'content', artifact_annotations.content,
                        'spans', artifact_annotations.spans,
                        'confidence', artifact_annotations.confidence
                    ) ORDER BY artifact_annotations.created_at, artifact_annotations.id
                ) AS annotations
                FROM artifact_annotations
                WHERE artifact_annotations.artifact_id = artifacts.id
            ) AS artifact_annotation_partials ON TRUE
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_chat_id(
        &self,
        chat_id: uuid::Uuid,
        page: Page,
    ) -> Result<PageResponse<types::ArtifactRow>, sqlx::Error> {
        let (cursor_id, cursor_at) = page.cursor.map(|cursor| (cursor.id, cursor.timestamp)).unzip();
        let data: Vec<types::ArtifactRow> = sqlx::query_as(
            r#"
            SELECT
                artifacts.id,
                artifacts.version,
                artifacts.name,
                artifacts.content,
                artifacts.context,
                artifacts.summary,
                artifacts.embedding,
                artifacts.confidence,
                artifacts.salience,
                artifacts.strength,
                COALESCE(artifact_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                to_jsonb((SELECT COUNT(*) FROM artifacts_tasks WHERE artifacts_tasks.artifact_id = artifacts.id)) AS tasks,
                artifacts.created_at,
                artifacts.updated_at
            FROM artifacts
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', artifact_annotations.id,
                        'content', artifact_annotations.content,
                        'spans', artifact_annotations.spans,
                        'confidence', artifact_annotations.confidence
                    ) ORDER BY artifact_annotations.created_at, artifact_annotations.id
                ) AS annotations
                FROM artifact_annotations
                WHERE artifact_annotations.artifact_id = artifacts.id
            ) AS artifact_annotation_partials ON TRUE
            JOIN chats_artifacts ON chats_artifacts.artifact_id = artifacts.id
            WHERE chats_artifacts.chat_id = $1
            AND ($2::timestamptz IS NULL OR ($5 AND (artifacts.created_at, artifacts.id) > ($2, $3::uuid)) OR (NOT $5 AND (artifacts.created_at, artifacts.id) < ($2, $3::uuid)))
            ORDER BY CASE WHEN $5 THEN artifacts.created_at END ASC, CASE WHEN $5 THEN artifacts.id END ASC,
                CASE WHEN NOT $5 THEN artifacts.created_at END DESC, CASE WHEN NOT $5 THEN artifacts.id END DESC
            LIMIT $4
            "#,
        )
        .bind(chat_id)
        .bind(cursor_at)
        .bind(cursor_id)
        .bind(i64::try_from(page.limit).unwrap_or(i64::MAX))
        .bind(matches!(page.direction, crate::Direction::Asc))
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
    pub async fn find_by_memory_id(&self, memory_id: uuid::Uuid) -> Result<Vec<types::ArtifactRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                artifacts.id,
                artifacts.version,
                artifacts.name,
                artifacts.content,
                artifacts.context,
                artifacts.summary,
                artifacts.embedding,
                artifacts.confidence,
                artifacts.salience,
                artifacts.strength,
                COALESCE(artifact_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                to_jsonb((SELECT COUNT(*) FROM artifacts_tasks WHERE artifacts_tasks.artifact_id = artifacts.id)) AS tasks,
                artifacts.created_at,
                artifacts.updated_at
            FROM artifacts
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', artifact_annotations.id,
                        'content', artifact_annotations.content,
                        'spans', artifact_annotations.spans,
                        'confidence', artifact_annotations.confidence
                    ) ORDER BY artifact_annotations.created_at, artifact_annotations.id
                ) AS annotations
                FROM artifact_annotations
                WHERE artifact_annotations.artifact_id = artifacts.id
            ) AS artifact_annotation_partials ON TRUE
            JOIN memories_artifacts ON memories_artifacts.artifact_id = artifacts.id
            WHERE memories_artifacts.memory_id = $1
            ORDER BY artifacts.created_at, artifacts.id
            "#,
        )
        .bind(memory_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_message_id(&self, message_id: uuid::Uuid) -> Result<Vec<types::ArtifactRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                artifacts.id,
                artifacts.version,
                artifacts.name,
                artifacts.content,
                artifacts.context,
                artifacts.summary,
                artifacts.embedding,
                artifacts.confidence,
                artifacts.salience,
                artifacts.strength,
                COALESCE(artifact_annotation_partials.annotations, ARRAY[]::jsonb[]) AS annotations,
                to_jsonb((SELECT COUNT(*) FROM artifacts_tasks WHERE artifacts_tasks.artifact_id = artifacts.id)) AS tasks,
                artifacts.created_at,
                artifacts.updated_at
            FROM artifacts
            LEFT JOIN LATERAL (
                SELECT array_agg(
                    jsonb_build_object(
                        'id', artifact_annotations.id,
                        'content', artifact_annotations.content,
                        'spans', artifact_annotations.spans,
                        'confidence', artifact_annotations.confidence
                    ) ORDER BY artifact_annotations.created_at, artifact_annotations.id
                ) AS annotations
                FROM artifact_annotations
                WHERE artifact_annotations.artifact_id = artifacts.id
            ) AS artifact_annotation_partials ON TRUE
            JOIN messages_artifacts ON messages_artifacts.artifact_id = artifacts.id
            WHERE messages_artifacts.message_id = $1
            ORDER BY artifacts.created_at, artifacts.id
            "#,
        )
        .bind(message_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self, value))]
    pub async fn create(&self, value: types::ArtifactRow) -> Result<types::ArtifactRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            INSERT INTO artifacts (
                id,
                type,
                name,
                content,
                context,
                summary,
                embedding,
                confidence,
                salience,
                strength,
                created_at,
                updated_at,
                version
            )
            VALUES (
                $1,
                $3::jsonb ->> 'type',
                $2,
                $3,
                $12,
                $4,
                $5,
                $6,
                $7,
                $8,
                $9,
                $10,
                $11
            )
            RETURNING
                ARRAY[]::jsonb[] AS annotations,
                to_jsonb((SELECT COUNT(*) FROM artifacts_tasks WHERE artifacts_tasks.artifact_id = artifacts.id)) AS tasks,
                id,
                version,
                name,
                content,
                context,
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
        .bind(value.name)
        .bind(value.content)
        .bind(value.summary)
        .bind(value.embedding)
        .bind(value.confidence)
        .bind(value.salience)
        .bind(value.strength)
        .bind(value.created_at)
        .bind(value.updated_at)
        .bind(value.version)
        .bind(value.context)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self, value))]
    pub async fn update(&self, value: types::ArtifactRow) -> Result<types::ArtifactRow, sqlx::Error> {
        let row: Option<types::ArtifactRow> = sqlx::query_as(
            r#"
            UPDATE artifacts
            SET
                version = version + 1,
                type = $3::jsonb ->> 'type',
                name = $2,
                content = $3,
                summary = $4,
                embedding = $5,
                confidence = $6,
                salience = GREATEST(salience, $7),
                strength = $8,
                updated_at = $9
            WHERE id = $1 AND version = $10
            RETURNING
                ARRAY[]::jsonb[] AS annotations,
                to_jsonb((SELECT COUNT(*) FROM artifacts_tasks WHERE artifacts_tasks.artifact_id = artifacts.id)) AS tasks,
                id,
                version,
                name,
                content,
                context,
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
        .bind(value.name)
        .bind(value.content)
        .bind(value.summary)
        .bind(value.embedding)
        .bind(value.confidence)
        .bind(value.salience)
        .bind(value.strength)
        .bind(chrono::Utc::now())
        .bind(value.version)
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
            DELETE FROM artifacts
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
pub struct ArtifactAnnotationStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> ArtifactAnnotationStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, artifact_id: uuid::Uuid, id: uuid::Uuid) -> Result<types::ArtifactAnnotationRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                version,
                artifact_id,
                content,
                spans,
                confidence,
                embedding,
                created_at,
                updated_at
            FROM artifact_annotations
            WHERE id = $1 AND artifact_id = $2
            "#,
        )
        .bind(id)
        .bind(artifact_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_artifact_id(&self, artifact_id: uuid::Uuid) -> Result<Vec<types::ArtifactAnnotationRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                version,
                artifact_id,
                content,
                spans,
                confidence,
                embedding,
                created_at,
                updated_at
            FROM artifact_annotations
            WHERE artifact_id = $1
            "#,
        )
        .bind(artifact_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_artifact_content(
        &self,
        artifact_id: uuid::Uuid,
        content: sqlx::types::JsonValue,
    ) -> Result<Option<types::ArtifactAnnotationRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT id, version, artifact_id, content, spans, confidence, embedding, created_at, updated_at
            FROM artifact_annotations
            WHERE artifact_id = $1 AND content = $2
            ORDER BY created_at, id
            LIMIT 1
            "#,
        )
        .bind(artifact_id)
        .bind(content)
        .fetch_optional(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::ArtifactAnnotationRow) -> Result<types::ArtifactAnnotationRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            INSERT INTO artifact_annotations (
                id,
                artifact_id,
                content,
                spans,
                confidence,
                embedding,
                created_at,
                updated_at,
                version
            )
            VALUES (
                $1,
                $2,
                $3,
                $4,
                $5,
                $6,
                $7,
                $8,
                $9
            )
            RETURNING
                id,
                version,
                artifact_id,
                content,
                spans,
                confidence,
                embedding,
                created_at,
                updated_at
            "#,
        )
        .bind(value.id)
        .bind(value.artifact_id)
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
    pub async fn update(&self, value: types::ArtifactAnnotationRow) -> Result<types::ArtifactAnnotationRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            UPDATE artifact_annotations
            SET
                version = version + 1,
                content = $2,
                spans = $3,
                confidence = $4,
                embedding = $5,
                updated_at = $6
            WHERE id = $1 AND version = $7 AND artifact_id = $8
            RETURNING
                id,
                version,
                artifact_id,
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
        .bind(value.artifact_id)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.artifact_id, value.id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, artifact_id: uuid::Uuid, id: uuid::Uuid) -> Result<(), sqlx::Error> {
        let result = sqlx::query(
            r#"
            DELETE FROM artifact_annotations
            WHERE id = $1 AND artifact_id = $2
            "#,
        )
        .bind(id)
        .bind(artifact_id)
        .execute(self.pool)
        .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound);
        }

        Ok(())
    }
}

#[derive(Copy, Clone)]
pub struct ArtifactTasksStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> ArtifactTasksStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, artifact_id: uuid::Uuid, task_id: uuid::Uuid) -> Result<types::ArtifactTaskRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                artifact_id,
                task_id,
                created_at
            FROM artifacts_tasks
            WHERE artifact_id = $1 AND task_id = $2
            "#,
        )
        .bind(artifact_id)
        .bind(task_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::ArtifactTaskRow) -> Result<types::ArtifactTaskRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO artifacts_tasks (
                artifact_id,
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
                artifact_id,
                task_id,
                created_at
            "#,
        )
        .bind(value.artifact_id)
        .bind(value.task_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.artifact_id, value.task_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM artifacts_tasks
            WHERE artifact_id = $1 AND task_id = $2
            "#,
        )
        .bind(id.0)
        .bind(id.1)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}
