#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, sqlx::FromRow)]
pub struct ChatRow {
    pub id: uuid::Uuid,
    pub parent_id: Option<uuid::Uuid>,
    pub version: i32,
    pub summary: Option<String>,
    #[serde(skip)]
    pub embedding: Option<pgvector::Vector>,
    pub confidence: f32,
    pub salience: f32,
    pub strength: f32,
    pub last_analyzed_id: Option<uuid::Uuid>,
    pub last_analyzed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub last_message_id: Option<uuid::Uuid>,
    pub last_message_at: Option<chrono::DateTime<chrono::Utc>>,
    pub last_message: Option<sqlx::types::JsonValue>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ChatEntityRow {
    pub chat_id: uuid::Uuid,
    pub entity_id: uuid::Uuid,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ChatArtifactRow {
    pub chat_id: uuid::Uuid,
    pub artifact_id: uuid::Uuid,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ChatTaskRow {
    pub chat_id: uuid::Uuid,
    pub task_id: uuid::Uuid,
    pub created_at: chrono::DateTime<chrono::Utc>,
}
