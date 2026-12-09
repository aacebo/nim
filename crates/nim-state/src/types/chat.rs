use crate::{ArtifactId, Embedding, EntityId, MessageId, MessagePartial, TaskId, Version};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Chat {
    pub id: ChatId,
    pub parent_id: Option<ChatId>,
    pub version: Version,
    pub summary: Option<String>,
    #[serde(skip)]
    pub embedding: Option<Embedding>,
    pub confidence: f32,
    pub salience: f32,
    pub strength: f32,
    pub last_analyzed_id: Option<MessageId>,
    pub last_analyzed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub last_message_id: Option<MessageId>,
    pub last_message_at: Option<chrono::DateTime<chrono::Utc>>,
    pub last_message: Option<MessagePartial>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChatId(uuid::Uuid);

impl ChatId {
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}

impl From<uuid::Uuid> for ChatId {
    fn from(value: uuid::Uuid) -> Self {
        Self(value)
    }
}

impl From<ChatId> for uuid::Uuid {
    fn from(value: ChatId) -> Self {
        value.0
    }
}

impl std::fmt::Display for ChatId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "chat_{}", self.0.simple())
    }
}

impl std::str::FromStr for ChatId {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value
            .strip_prefix("chat_")
            .ok_or_else(|| nim_error::Diagnostic::message("invalid chat id"))?;

        Ok(Self(uuid::Uuid::parse_str(value)?))
    }
}

impl serde::Serialize for ChatId {
    fn serialize<S>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for ChatId {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

impl From<nim_store::ChatRow> for Chat {
    fn from(value: nim_store::ChatRow) -> Self {
        Self {
            id: value.id.into(),
            parent_id: value.parent_id.map(Into::into),
            version: value.version.into(),
            summary: value.summary,
            embedding: value.embedding.map(Into::into),
            confidence: value.confidence,
            salience: value.salience,
            strength: value.strength,
            last_analyzed_id: value.last_analyzed_id.map(Into::into),
            last_analyzed_at: value.last_analyzed_at,
            last_message_id: value.last_message_id.map(Into::into),
            last_message_at: value.last_message_at,
            last_message: value.last_message.and_then(|v| serde_json::from_value(v).ok()),
            created_at: value.created_at,
            updated_at: value.updated_at,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChatEntity {
    pub chat_id: ChatId,
    pub entity_id: EntityId,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<nim_store::ChatEntityRow> for ChatEntity {
    fn from(value: nim_store::ChatEntityRow) -> Self {
        Self {
            chat_id: value.chat_id.into(),
            entity_id: value.entity_id.into(),
            created_at: value.created_at,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChatArtifact {
    pub chat_id: ChatId,
    pub artifact_id: ArtifactId,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<nim_store::ChatArtifactRow> for ChatArtifact {
    fn from(value: nim_store::ChatArtifactRow) -> Self {
        Self {
            chat_id: value.chat_id.into(),
            artifact_id: value.artifact_id.into(),
            created_at: value.created_at,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ChatTask {
    pub chat_id: ChatId,
    pub task_id: TaskId,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<nim_store::ChatTaskRow> for ChatTask {
    fn from(value: nim_store::ChatTaskRow) -> Self {
        Self {
            chat_id: value.chat_id.into(),
            task_id: value.task_id.into(),
            created_at: value.created_at,
        }
    }
}
