#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TaskRow {
    pub id: uuid::Uuid,
    pub parent_id: Option<uuid::Uuid>,
    pub version: i32,
    pub name: String,
    pub source: sqlx::types::JsonValue,
    pub status: sqlx::types::JsonValue,
    pub events: sqlx::types::JsonValue,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TaskEventRow {
    pub id: uuid::Uuid,
    pub task_id: uuid::Uuid,
    pub name: String,
    pub content: sqlx::types::JsonValue,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TaskEventGroupRow {
    pub name: String,
    pub first_id: uuid::Uuid,
    pub last_id: uuid::Uuid,
    pub count: i64,
    pub created_at: chrono::DateTime<chrono::Utc>,
}
