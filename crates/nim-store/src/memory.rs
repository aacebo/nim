use crate::{Cursor, Page, PageResponse, types};

#[derive(Copy, Clone)]
pub struct MemoryStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MemoryStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find(&self, page: Page) -> Result<PageResponse<types::MemoryRow>, sqlx::Error> {
        let (cursor_id, cursor_at) = page.cursor.map(|cursor| (cursor.id, cursor.timestamp)).unzip();
        let data: Vec<types::MemoryRow> = sqlx::query_as(
            r#"
            SELECT
                id,
                version,
                type,
                sources,
                context,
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
                        ORDER BY memories_artifacts.created_at, artifacts.id
                    )
                    FROM memories_artifacts
                    JOIN artifacts ON artifacts.id = memories_artifacts.artifact_id
                    WHERE memories_artifacts.memory_id = memories.id
                ), '[]'::jsonb) AS artifacts,
                summary,
                embedding,
                salience,
                strength,
                confidence,
                recalls,
                recalled_at,
                created_at,
                updated_at
            FROM memories
            WHERE ($1::timestamptz IS NULL OR ($4 AND (created_at, id) > ($1, $2::uuid)) OR (NOT $4 AND (created_at, id) < ($1, $2::uuid)))
            ORDER BY CASE WHEN $4 THEN created_at END ASC, CASE WHEN $4 THEN id END ASC,
                CASE WHEN NOT $4 THEN created_at END DESC, CASE WHEN NOT $4 THEN id END DESC
            LIMIT $3
            "#,
        )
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
    pub async fn find_by_id(&self, id: uuid::Uuid) -> Result<types::MemoryRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                version,
                type,
                sources,
                context,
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
                        ORDER BY memories_artifacts.created_at, artifacts.id
                    )
                    FROM memories_artifacts
                    JOIN artifacts ON artifacts.id = memories_artifacts.artifact_id
                    WHERE memories_artifacts.memory_id = memories.id
                ), '[]'::jsonb) AS artifacts,
                summary,
                embedding,
                salience,
                strength,
                confidence,
                recalls,
                recalled_at,
                created_at,
                updated_at
            FROM memories
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_artifact_id(&self, artifact_id: uuid::Uuid) -> Result<Vec<types::MemoryRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                memories.id,
                memories.version,
                memories.type,
                memories.sources,
                memories.context,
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
                        ORDER BY memories_artifacts.created_at, artifacts.id
                    )
                    FROM memories_artifacts
                    JOIN artifacts ON artifacts.id = memories_artifacts.artifact_id
                    WHERE memories_artifacts.memory_id = memories.id
                ), '[]'::jsonb) AS artifacts,
                memories.summary,
                memories.embedding,
                memories.salience,
                memories.strength,
                memories.confidence,
                memories.recalls,
                memories.recalled_at,
                memories.created_at,
                memories.updated_at
            FROM memories
            JOIN memories_artifacts ON memories_artifacts.memory_id = memories.id
            WHERE memories_artifacts.artifact_id = $1
            ORDER BY memories.id
            "#,
        )
        .bind(artifact_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_chat_id(&self, chat_id: uuid::Uuid) -> Result<Vec<types::MemoryRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                memories.id,
                memories.version,
                memories.type,
                memories.sources,
                memories.context,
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
                        ORDER BY memories_artifacts.created_at, artifacts.id
                    )
                    FROM memories_artifacts
                    JOIN artifacts ON artifacts.id = memories_artifacts.artifact_id
                    WHERE memories_artifacts.memory_id = memories.id
                ), '[]'::jsonb) AS artifacts,
                memories.summary,
                memories.embedding,
                memories.salience,
                memories.strength,
                memories.confidence,
                memories.recalls,
                memories.recalled_at,
                memories.created_at,
                memories.updated_at
            FROM memories
            JOIN memories_chats ON memories_chats.memory_id = memories.id
            WHERE memories_chats.chat_id = $1
            ORDER BY memories.id
            "#,
        )
        .bind(chat_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_relation_id(&self, relation_id: uuid::Uuid) -> Result<Vec<types::MemoryRow>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                memories.id,
                memories.version,
                memories.type,
                memories.sources,
                memories.context,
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
                        ORDER BY memories_artifacts.created_at, artifacts.id
                    )
                    FROM memories_artifacts
                    JOIN artifacts ON artifacts.id = memories_artifacts.artifact_id
                    WHERE memories_artifacts.memory_id = memories.id
                ), '[]'::jsonb) AS artifacts,
                memories.summary,
                memories.embedding,
                memories.salience,
                memories.strength,
                memories.confidence,
                memories.recalls,
                memories.recalled_at,
                memories.created_at,
                memories.updated_at
            FROM memories
            JOIN memories_relations ON memories_relations.source_id = memories.id
            WHERE memories_relations.target_id = $1
            ORDER BY memories.id
            "#,
        )
        .bind(relation_id)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MemoryRow) -> Result<types::MemoryRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            INSERT INTO memories (
                id,
                version,
                type,
                sources,
                context,
                summary,
                embedding,
                salience,
                strength,
                confidence,
                recalls,
                recalled_at,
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
                $7,
                $8,
                $9,
                $10,
                $11,
                $12,
                $13,
                $14
            )
            RETURNING
                id,
                version,
                type,
                sources,
                context,
                '[]'::jsonb AS artifacts,
                summary,
                embedding,
                salience,
                strength,
                confidence,
                recalls,
                recalled_at,
                created_at,
                updated_at
            "#,
        )
        .bind(value.id)
        .bind(value.version)
        .bind(value.ty)
        .bind(value.sources)
        .bind(value.context)
        .bind(value.summary)
        .bind(value.embedding)
        .bind(value.salience)
        .bind(value.strength)
        .bind(value.confidence)
        .bind(value.recalls)
        .bind(value.recalled_at)
        .bind(value.created_at)
        .bind(value.updated_at)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn update(&self, value: types::MemoryRow) -> Result<types::MemoryRow, sqlx::Error> {
        let row: Option<types::MemoryRow> = sqlx::query_as(
            r#"
            UPDATE memories
            SET
                version = version + 1,
                type = $2,
                sources = $3,
                context = $4,
                summary = $5,
                embedding = $6,
                salience = GREATEST(salience, $7),
                strength = $8,
                confidence = $9,
                recalls = $10,
                recalled_at = $11,
                updated_at = $12
            WHERE id = $1 AND version = $13
            RETURNING
                id,
                version,
                type,
                sources,
                context,
                '[]'::jsonb AS artifacts,
                summary,
                embedding,
                salience,
                strength,
                confidence,
                recalls,
                recalled_at,
                created_at,
                updated_at
            "#,
        )
        .bind(value.id)
        .bind(value.ty)
        .bind(value.sources)
        .bind(value.context)
        .bind(value.summary)
        .bind(value.embedding)
        .bind(value.salience)
        .bind(value.strength)
        .bind(value.confidence)
        .bind(value.recalls)
        .bind(value.recalled_at)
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
            DELETE FROM memories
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
pub struct MemoryRelationsStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MemoryRelationsStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_memory_ids(&self, ids: &[uuid::Uuid]) -> Result<Vec<types::MemoryRelationRow>, sqlx::Error> {
        sqlx::query_as(
            "SELECT source_id, target_id, created_at FROM memories_relations WHERE source_id = ANY($1) OR target_id = ANY($1)",
        )
        .bind(ids)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(
        &self,
        source_id: uuid::Uuid,
        target_id: uuid::Uuid,
    ) -> Result<types::MemoryRelationRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                source_id,
                target_id,
                created_at
            FROM memories_relations
            WHERE source_id = $1 AND target_id = $2
            "#,
        )
        .bind(source_id)
        .bind(target_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MemoryRelationRow) -> Result<types::MemoryRelationRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO memories_relations (
                source_id,
                target_id,
                created_at
            )
            VALUES (
                $1,
                $2,
                $3
            )
            ON CONFLICT DO NOTHING
            RETURNING
                source_id,
                target_id,
                created_at
            "#,
        )
        .bind(value.source_id)
        .bind(value.target_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.source_id, value.target_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM memories_relations
            WHERE source_id = $1 AND target_id = $2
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
pub struct MemoryArtifactsStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MemoryArtifactsStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(
        &self,
        memory_id: uuid::Uuid,
        artifact_id: uuid::Uuid,
    ) -> Result<types::MemoryArtifactRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                memory_id,
                artifact_id,
                created_at
            FROM memories_artifacts
            WHERE memory_id = $1 AND artifact_id = $2
            "#,
        )
        .bind(memory_id)
        .bind(artifact_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MemoryArtifactRow) -> Result<types::MemoryArtifactRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO memories_artifacts (
                memory_id,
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
                memory_id,
                artifact_id,
                created_at
            "#,
        )
        .bind(value.memory_id)
        .bind(value.artifact_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.memory_id, value.artifact_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM memories_artifacts
            WHERE memory_id = $1 AND artifact_id = $2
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
pub struct MemoryChatsStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MemoryChatsStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, memory_id: uuid::Uuid, chat_id: uuid::Uuid) -> Result<types::MemoryChatRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                memory_id,
                chat_id,
                created_at
            FROM memories_chats
            WHERE memory_id = $1 AND chat_id = $2
            "#,
        )
        .bind(memory_id)
        .bind(chat_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MemoryChatRow) -> Result<types::MemoryChatRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO memories_chats (
                memory_id,
                chat_id,
                created_at
            )
            VALUES (
                $1,
                $2,
                $3
            )
            ON CONFLICT DO NOTHING
            RETURNING
                memory_id,
                chat_id,
                created_at
            "#,
        )
        .bind(value.memory_id)
        .bind(value.chat_id)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.memory_id, value.chat_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM memories_chats
            WHERE memory_id = $1 AND chat_id = $2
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
pub struct MemoryRecallsStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> MemoryRecallsStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, memory_id: uuid::Uuid, recall_id: uuid::Uuid) -> Result<types::MemoryRecallRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                memory_id,
                recall_id,
                score,
                created_at
            FROM memories_recalls
            WHERE memory_id = $1 AND recall_id = $2
            "#,
        )
        .bind(memory_id)
        .bind(recall_id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::MemoryRecallRow) -> Result<types::MemoryRecallRow, sqlx::Error> {
        let row = sqlx::query_as(
            r#"
            INSERT INTO memories_recalls (
                memory_id,
                recall_id,
                score,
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
                memory_id,
                recall_id,
                score,
                created_at
            "#,
        )
        .bind(value.memory_id)
        .bind(value.recall_id)
        .bind(value.score)
        .bind(value.created_at)
        .fetch_optional(self.pool)
        .await?;

        match row {
            Some(row) => Ok(row),
            None => self.find_by_id(value.memory_id, value.recall_id).await,
        }
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: (uuid::Uuid, uuid::Uuid)) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM memories_recalls
            WHERE memory_id = $1 AND recall_id = $2
            "#,
        )
        .bind(id.0)
        .bind(id.1)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}
