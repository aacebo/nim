mod filters;
mod item;
mod time;

pub use filters::*;
pub use item::*;
pub use time::*;

use crate::types;

#[derive(Copy, Clone)]
pub struct SearchStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> SearchStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip_all)]
    pub async fn memories(
        &self,
        embedding: &[f32],
        filter: MemoryFilter,
    ) -> Result<Vec<SearchItem<types::MemoryRow>>, sqlx::Error> {
        sqlx::query_as(
            r#"
                SELECT
                    (1 - LEAST(memories.embedding <=> $1::vector, artifacts.distance, annotations.distance,
                        chats.distance, messages.distance, message_annotations.distance))::real AS similarity,
                    to_jsonb(memories) || jsonb_build_object('artifacts', COALESCE((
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
                    ), '[]'::jsonb)) AS "inner"
                FROM memories
                LEFT JOIN (
                    SELECT memories_artifacts.memory_id, MIN(artifacts.embedding <=> $1::vector) AS distance
                    FROM artifacts
                    JOIN memories_artifacts ON memories_artifacts.artifact_id = artifacts.id
                    WHERE artifacts.embedding IS NOT NULL
                    GROUP BY memories_artifacts.memory_id
                ) AS artifacts ON artifacts.memory_id = memories.id
                LEFT JOIN (
                    SELECT memories_artifacts.memory_id, MIN(annotations.embedding <=> $1::vector) AS distance
                    FROM artifact_annotations AS annotations
                    JOIN memories_artifacts ON memories_artifacts.artifact_id = annotations.artifact_id
                    WHERE annotations.embedding IS NOT NULL
                    GROUP BY memories_artifacts.memory_id
                ) AS annotations ON annotations.memory_id = memories.id
                LEFT JOIN (
                    SELECT memories_chats.memory_id, MIN(chats.embedding <=> $1::vector) AS distance
                    FROM chats
                    JOIN memories_chats ON memories_chats.chat_id = chats.id
                    WHERE chats.embedding IS NOT NULL
                    GROUP BY memories_chats.memory_id
                ) AS chats ON chats.memory_id = memories.id
                LEFT JOIN (
                    SELECT memories_chats.memory_id, MIN(messages.embedding <=> $1::vector) AS distance
                    FROM messages
                    JOIN memories_chats ON memories_chats.chat_id = messages.chat_id
                    WHERE messages.embedding IS NOT NULL
                    GROUP BY memories_chats.memory_id
                ) AS messages ON messages.memory_id = memories.id
                LEFT JOIN (
                    SELECT memories_chats.memory_id, MIN(message_annotations.embedding <=> $1::vector) AS distance
                    FROM message_annotations
                    JOIN messages ON messages.id = message_annotations.message_id
                    JOIN memories_chats ON memories_chats.chat_id = messages.chat_id
                    WHERE message_annotations.embedding IS NOT NULL
                    GROUP BY memories_chats.memory_id
                ) AS message_annotations ON message_annotations.memory_id = memories.id
                WHERE (memories.embedding IS NOT NULL OR artifacts.distance IS NOT NULL OR annotations.distance IS NOT NULL
                    OR chats.distance IS NOT NULL OR messages.distance IS NOT NULL OR message_annotations.distance IS NOT NULL)
                AND ($2::text IS NULL OR memories.type = $2)
                AND ($5::tstzrange IS NULL OR memories.created_at <@ $5::tstzrange)
                AND (1 - LEAST(memories.embedding <=> $1::vector, artifacts.distance, annotations.distance,
                    chats.distance, messages.distance, message_annotations.distance))::real >= $4
                ORDER BY similarity DESC, memories.created_at DESC, memories.id
                LIMIT $3;
            "#,
        )
        .bind(pgvector::Vector::from(embedding.to_vec()))
        .bind(filter.ty)
        .bind(filter.limit.map(|v| v as i64).unwrap_or(10))
        .bind(filter.min_score.unwrap_or(0.2))
        .bind(filter.created_at)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn chats(&self, embedding: &[f32], filter: ChatFilter) -> Result<Vec<SearchItem<types::ChatRow>>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                (1 - (embedding <=> $1::vector))::real AS similarity,
                (to_jsonb(chats) || jsonb_build_object('embedding', chats.embedding::text::jsonb)) AS "inner"
            FROM chats
            WHERE embedding IS NOT NULL
            AND (1 - (embedding <=> $1::vector))::real >= $2
            ORDER BY similarity DESC, created_at DESC, id
            LIMIT $3
            "#,
        )
        .bind(pgvector::Vector::from(embedding.to_vec()))
        .bind(filter.min_score.unwrap_or(0.2))
        .bind(filter.limit.map(|value| value as i64).unwrap_or(10))
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn messages(
        &self,
        embedding: &[f32],
        filter: MessageFilter,
    ) -> Result<Vec<SearchItem<types::MessageRow>>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                (1 - (embedding <=> $1::vector))::real AS similarity,
                (to_jsonb(messages) || jsonb_build_object(
                    'embedding', messages.embedding::text::jsonb,
                    'annotations', COALESCE(to_jsonb(message_annotation_partials.annotations), '[]'::jsonb),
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
                        WHERE messages_artifacts.message_id = messages.id
                    ), '[]'::jsonb),
                    'tasks', COALESCE((
                        SELECT jsonb_agg(
                            jsonb_build_object(
                                'id', tasks.id,
                                'name', tasks.name,
                                'source', tasks.source,
                                'status', tasks.status,
                                'external_id', messages_tasks.external_id,
                                'created_at', tasks.created_at,
                                'updated_at', tasks.updated_at
                            ) ORDER BY messages_tasks.created_at, tasks.id
                        )
                        FROM messages_tasks
                        JOIN tasks ON tasks.id = messages_tasks.task_id
                        WHERE messages_tasks.message_id = messages.id
                    ), '[]'::jsonb)
                )) AS "inner"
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
            WHERE embedding IS NOT NULL
            AND (1 - (embedding <=> $1::vector))::real >= $2
            AND ($4::uuid IS NULL OR chat_id = $4)
            AND ($5::text IS NULL OR content->>'role' = $5)
            ORDER BY similarity DESC, created_at DESC, id
            LIMIT $3
            "#,
        )
        .bind(pgvector::Vector::from(embedding.to_vec()))
        .bind(filter.min_score.unwrap_or(0.2))
        .bind(filter.limit.map(|value| value as i64).unwrap_or(10))
        .bind(filter.chat_id)
        .bind(filter.role)
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn artifacts(&self, embedding: &[f32], filter: Filter) -> Result<Vec<SearchItem<types::ArtifactRow>>, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                (1 - LEAST(artifacts.embedding <=> $1::vector, annotations.distance))::real AS similarity,
                (to_jsonb(artifacts) || jsonb_build_object(
                    'embedding', artifacts.embedding::text::jsonb,
                    'annotations', COALESCE(to_jsonb(artifact_annotation_partials.annotations), '[]'::jsonb)
                )) AS "inner"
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
            LEFT JOIN (
                SELECT artifact_id, MIN(embedding <=> $1::vector) AS distance
                FROM artifact_annotations
                WHERE embedding IS NOT NULL
                GROUP BY artifact_id
            ) AS annotations ON annotations.artifact_id = artifacts.id
            WHERE (artifacts.embedding IS NOT NULL OR annotations.distance IS NOT NULL)
            AND (1 - LEAST(artifacts.embedding <=> $1::vector, annotations.distance))::real >= $2
            ORDER BY similarity DESC, artifacts.created_at DESC, artifacts.id
            LIMIT $3
            "#,
        )
        .bind(pgvector::Vector::from(embedding.to_vec()))
        .bind(filter.min_score.unwrap_or(0.2))
        .bind(filter.limit.map(|value| value as i64).unwrap_or(10))
        .fetch_all(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn all(&self, embedding: &[f32], filter: Filter) -> Result<Vec<SearchItem<types::RecordRow>>, sqlx::Error> {
        sqlx::query_as(
            r#"
            WITH artifact_distances AS (
                SELECT artifacts.*, LEAST(artifacts.embedding <=> $1::vector, annotations.distance) AS distance
                FROM artifacts
                LEFT JOIN (
                    SELECT artifact_id, MIN(embedding <=> $1::vector) AS distance
                    FROM artifact_annotations
                    WHERE embedding IS NOT NULL
                    GROUP BY artifact_id
                ) AS annotations ON annotations.artifact_id = artifacts.id
            ), records AS (
                SELECT 'artifact'::text AS record_type, artifacts.id, artifacts.created_at,
                    (1 - artifacts.distance)::real AS similarity,
                    (to_jsonb(artifacts) || jsonb_build_object(
                        'embedding', artifacts.embedding::text::jsonb,
                        'annotations', COALESCE(to_jsonb(artifact_annotation_partials.annotations), '[]'::jsonb)
                    )) - 'distance' AS "inner"
                FROM artifact_distances AS artifacts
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
                UNION ALL
                SELECT 'chat'::text AS record_type, chats.id, chats.created_at,
                    (1 - (chats.embedding <=> $1::vector))::real AS similarity,
                    (to_jsonb(chats) || jsonb_build_object('embedding', chats.embedding::text::jsonb)) AS "inner"
                FROM chats
                WHERE chats.embedding IS NOT NULL
                UNION ALL
                SELECT 'message'::text AS record_type, messages.id, messages.created_at,
                    (1 - (messages.embedding <=> $1::vector))::real AS similarity,
                    (to_jsonb(messages) || jsonb_build_object(
                        'embedding', messages.embedding::text::jsonb,
                        'annotations', COALESCE(to_jsonb(message_annotation_partials.annotations), '[]'::jsonb),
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
                            WHERE messages_artifacts.message_id = messages.id
                        ), '[]'::jsonb),
                        'tasks', COALESCE((
                            SELECT jsonb_agg(
                                jsonb_build_object(
                                    'id', tasks.id,
                                    'name', tasks.name,
                                    'source', tasks.source,
                                    'status', tasks.status,
                                    'external_id', messages_tasks.external_id,
                                    'created_at', tasks.created_at,
                                    'updated_at', tasks.updated_at
                                ) ORDER BY messages_tasks.created_at, tasks.id
                            )
                            FROM messages_tasks
                            JOIN tasks ON tasks.id = messages_tasks.task_id
                            WHERE messages_tasks.message_id = messages.id
                        ), '[]'::jsonb)
                    )) AS "inner"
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
                WHERE messages.embedding IS NOT NULL
                UNION ALL
                SELECT 'memory'::text AS record_type, memories.id, memories.created_at,
                    (1 - LEAST(memories.embedding <=> $1::vector, MIN(artifacts.distance),
                        MIN(chats.distance), MIN(messages.distance), MIN(message_annotations.distance)))::real AS similarity,
                    to_jsonb(memories) || jsonb_build_object('artifacts', COALESCE((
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
                    ), '[]'::jsonb)) AS "inner"
                FROM memories
                LEFT JOIN memories_artifacts ON memories_artifacts.memory_id = memories.id
                LEFT JOIN artifact_distances AS artifacts ON artifacts.id = memories_artifacts.artifact_id
                LEFT JOIN (
                    SELECT memories_chats.memory_id, MIN(chats.embedding <=> $1::vector) AS distance
                    FROM chats
                    JOIN memories_chats ON memories_chats.chat_id = chats.id
                    WHERE chats.embedding IS NOT NULL
                    GROUP BY memories_chats.memory_id
                ) AS chats ON chats.memory_id = memories.id
                LEFT JOIN (
                    SELECT memories_chats.memory_id, MIN(messages.embedding <=> $1::vector) AS distance
                    FROM messages
                    JOIN memories_chats ON memories_chats.chat_id = messages.chat_id
                    WHERE messages.embedding IS NOT NULL
                    GROUP BY memories_chats.memory_id
                ) AS messages ON messages.memory_id = memories.id
                LEFT JOIN (
                    SELECT memories_chats.memory_id, MIN(message_annotations.embedding <=> $1::vector) AS distance
                    FROM message_annotations
                    JOIN messages ON messages.id = message_annotations.message_id
                    JOIN memories_chats ON memories_chats.chat_id = messages.chat_id
                    WHERE message_annotations.embedding IS NOT NULL
                    GROUP BY memories_chats.memory_id
                ) AS message_annotations ON message_annotations.memory_id = memories.id
                GROUP BY memories.id
            )
            SELECT similarity, "inner" FROM records
            WHERE similarity >= $2
            ORDER BY similarity DESC, created_at DESC, record_type, id
            LIMIT $3
            "#,
        )
        .bind(pgvector::Vector::from(embedding.to_vec()))
        .bind(filter.min_score.unwrap_or(0.2))
        .bind(filter.limit.map(|value| value as i64).unwrap_or(10))
        .fetch_all(self.pool)
        .await
    }
}
