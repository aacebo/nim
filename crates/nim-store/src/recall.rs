use crate::types;

#[derive(Copy, Clone)]
pub struct RecallStorage<'a> {
    pool: &'a sqlx::PgPool,
}

impl<'a> RecallStorage<'a> {
    pub fn new(pool: &'a sqlx::PgPool) -> Self {
        Self { pool }
    }

    #[tracing::instrument(skip(self))]
    pub async fn find_by_id(&self, id: uuid::Uuid) -> Result<types::RecallRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            SELECT
                id,
                trigger,
                source,
                query,
                created_at
            FROM recalls
            WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn create(&self, value: types::RecallRow) -> Result<types::RecallRow, sqlx::Error> {
        sqlx::query_as(
            r#"
            INSERT INTO recalls (
                id,
                trigger,
                source,
                query,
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
                trigger,
                source,
                query,
                created_at
            "#,
        )
        .bind(value.id)
        .bind(value.trigger)
        .bind(value.source)
        .bind(value.query)
        .bind(value.created_at)
        .fetch_one(self.pool)
        .await
    }

    #[tracing::instrument(skip(self))]
    pub async fn delete(&self, id: uuid::Uuid) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            DELETE FROM recalls
            WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(self.pool)
        .await?;
        Ok(())
    }
}
