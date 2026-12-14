use crate::{
    AnnotationContent, AnnotationId, AnnotationPartial, ArtifactPartial, ChatId, ContextAttribute, CountOrArray, Embedding, Span,
    TaskId, TaskPartial, Version,
};
use nim_chat::ChatMessage;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub id: MessageId,
    pub chat_id: ChatId,
    pub reply_to_id: Option<MessageId>,
    pub version: Version,
    pub content: ChatMessage,
    pub context: Vec<ContextAttribute>,
    pub summary: Option<String>,
    #[serde(skip)]
    pub embedding: Option<Embedding>,
    pub confidence: f32,
    pub salience: f32,
    pub strength: f32,
    pub annotations: Vec<AnnotationPartial>,
    pub artifacts: Vec<ArtifactPartial>,
    #[serde(default)]
    pub tasks: CountOrArray<TaskPartial>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MessagePartial {
    pub id: MessageId,
    pub content: ChatMessage,
    #[serde(default)]
    pub artifacts: Vec<ArtifactPartial>,
    pub summary: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct MessageId(uuid::Uuid);

impl MessageId {
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}

impl From<uuid::Uuid> for MessageId {
    fn from(value: uuid::Uuid) -> Self {
        Self(value)
    }
}

impl From<MessageId> for uuid::Uuid {
    fn from(value: MessageId) -> Self {
        value.0
    }
}

impl std::fmt::Display for MessageId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "message_{}", self.0.simple())
    }
}

impl std::str::FromStr for MessageId {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value
            .strip_prefix("message_")
            .ok_or_else(|| nim_error::Diagnostic::message("invalid message id"))?;

        Ok(Self(uuid::Uuid::parse_str(value)?))
    }
}

impl serde::Serialize for MessageId {
    fn serialize<S>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for MessageId {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

impl TryFrom<nim_store::MessageRow> for Message {
    type Error = nim_error::Diagnostic;

    fn try_from(value: nim_store::MessageRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            chat_id: value.chat_id.into(),
            reply_to_id: value.reply_to_id.map(Into::into),
            version: value.version.into(),
            content: serde_json::from_value(value.content)?,
            context: serde_json::from_value(value.context)?,
            summary: value.summary,
            embedding: value.embedding.map(Into::into),
            confidence: value.confidence,
            salience: value.salience,
            strength: value.strength,
            annotations: value
                .annotations
                .into_iter()
                .map(TryInto::try_into)
                .collect::<nim_error::Result<_>>()?,
            artifacts: serde_json::from_value(value.artifacts)?,
            tasks: match serde_json::from_value::<CountOrArray<serde_json::Value>>(value.tasks)? {
                CountOrArray::Count(count) => CountOrArray::Count(count),
                CountOrArray::Array(tasks) => {
                    CountOrArray::Array(tasks.into_iter().map(TryInto::try_into).collect::<nim_error::Result<_>>()?)
                }
            },
            created_at: value.created_at,
            updated_at: value.updated_at,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MessageAnnotation {
    pub id: AnnotationId,
    pub version: Version,
    pub message_id: MessageId,
    #[serde(flatten)]
    pub content: AnnotationContent,
    pub spans: Vec<Span>,
    pub confidence: f32,
    #[serde(skip)]
    pub embedding: Option<Embedding>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl TryFrom<nim_store::MessageAnnotationRow> for MessageAnnotation {
    type Error = nim_error::Diagnostic;

    fn try_from(value: nim_store::MessageAnnotationRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            version: value.version.into(),
            message_id: value.message_id.into(),
            content: serde_json::from_value(value.content)?,
            spans: serde_json::from_value(value.spans)?,
            confidence: value.confidence,
            embedding: value.embedding.map(Into::into),
            created_at: value.created_at,
            updated_at: value.updated_at,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MessageTask {
    pub message_id: MessageId,
    pub task_id: TaskId,
    pub external_id: Option<String>,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<nim_store::MessageTaskRow> for MessageTask {
    fn from(value: nim_store::MessageTaskRow) -> Self {
        Self {
            message_id: value.message_id.into(),
            task_id: value.task_id.into(),
            external_id: value.external_id,
            created_at: value.created_at,
        }
    }
}
