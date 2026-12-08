#[derive(Debug, Clone, sqlx::FromRow)]
pub struct RecallRow {
    pub id: uuid::Uuid,
    pub trigger: String,
    pub source: String,
    pub query: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}
