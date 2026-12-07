use crate::{ArtifactId, ChatId, MessageId, ModelId, Source, Version};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Task {
    pub id: TaskId,
    pub parent_id: Option<TaskId>,
    pub version: Version,
    pub name: String,
    pub source: Source,
    #[serde(flatten)]
    pub status: TaskStatus,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TaskPartial {
    pub id: TaskId,
    pub external_id: Option<String>,
    pub name: String,
    pub source: Source,
    #[serde(flatten)]
    pub status: TaskStatus,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<TaskEvent>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl TryFrom<serde_json::Value> for TaskPartial {
    type Error = nim_error::Diagnostic;

    fn try_from(value: serde_json::Value) -> Result<Self, Self::Error> {
        #[derive(serde::Deserialize)]
        struct EventData {
            id: uuid::Uuid,
            task_id: uuid::Uuid,
            name: String,
            content: TaskContent,
            created_at: chrono::DateTime<chrono::Utc>,
        }

        #[derive(serde::Deserialize)]
        struct Data {
            id: uuid::Uuid,
            name: String,
            source: Source,
            status: TaskStatus,
            external_id: Option<String>,
            #[serde(default)]
            events: Vec<EventData>,
            created_at: chrono::DateTime<chrono::Utc>,
            updated_at: chrono::DateTime<chrono::Utc>,
        }

        let value: Data = serde_json::from_value(value)?;

        Ok(Self {
            id: value.id.into(),
            name: value.name,
            source: value.source,
            status: value.status,
            external_id: value.external_id,
            events: value
                .events
                .into_iter()
                .map(|event| TaskEvent {
                    id: event.id.into(),
                    task_id: event.task_id.into(),
                    name: event.name,
                    content: event.content,
                    created_at: event.created_at,
                })
                .collect(),
            created_at: value.created_at,
            updated_at: value.updated_at,
        })
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TaskId(uuid::Uuid);

impl TaskId {
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}

impl From<uuid::Uuid> for TaskId {
    fn from(value: uuid::Uuid) -> Self {
        Self(value)
    }
}

impl From<TaskId> for uuid::Uuid {
    fn from(value: TaskId) -> Self {
        value.0
    }
}

impl std::fmt::Display for TaskId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "task_{}", self.0.simple())
    }
}

impl std::str::FromStr for TaskId {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value
            .strip_prefix("task_")
            .ok_or_else(|| nim_error::Diagnostic::message("invalid task id"))?;

        Ok(Self(uuid::Uuid::parse_str(value)?))
    }
}

impl serde::Serialize for TaskId {
    fn serialize<S>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for TaskId {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

impl TryFrom<nim_store::TaskRow> for Task {
    type Error = nim_error::Diagnostic;

    fn try_from(value: nim_store::TaskRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            parent_id: value.parent_id.map(Into::into),
            version: value.version.into(),
            name: value.name,
            source: serde_json::from_value(value.source)?,
            status: serde_json::from_value(value.status)?,
            created_at: value.created_at,
            updated_at: value.updated_at,
        })
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ModelTask {
    pub model_id: ModelId,
    pub task_id: TaskId,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<nim_store::ModelTaskRow> for ModelTask {
    fn from(value: nim_store::ModelTaskRow) -> Self {
        Self {
            model_id: value.model_id.into(),
            task_id: value.task_id.into(),
            created_at: value.created_at,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ArtifactTask {
    pub artifact_id: ArtifactId,
    pub task_id: TaskId,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

impl From<nim_store::ArtifactTaskRow> for ArtifactTask {
    fn from(value: nim_store::ArtifactTaskRow) -> Self {
        Self {
            artifact_id: value.artifact_id.into(),
            task_id: value.task_id.into(),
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

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    Started {
        output: Option<TaskOutput>,
        started_at: chrono::DateTime<chrono::Utc>,
    },
    Complete {
        output: Option<TaskOutput>,
        started_at: chrono::DateTime<chrono::Utc>,
        ended_at: chrono::DateTime<chrono::Utc>,
    },
    Error {
        reason: String,
        started_at: chrono::DateTime<chrono::Utc>,
        ended_at: chrono::DateTime<chrono::Utc>,
    },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum TaskOutput {
    Object(TaskContent),
    Array(Vec<TaskContent>),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TaskContent {
    Text { text: String },
    Json { json: serde_json::Value },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TaskEvent {
    pub id: TaskEventId,
    pub task_id: TaskId,
    pub name: String,
    pub content: TaskContent,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct TaskEventId(uuid::Uuid);

impl TaskEventId {
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}

impl From<uuid::Uuid> for TaskEventId {
    fn from(value: uuid::Uuid) -> Self {
        Self(value)
    }
}

impl From<TaskEventId> for uuid::Uuid {
    fn from(value: TaskEventId) -> Self {
        value.0
    }
}

impl std::fmt::Display for TaskEventId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "task_event_{}", self.0.simple())
    }
}

impl std::str::FromStr for TaskEventId {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value
            .strip_prefix("task_event_")
            .ok_or_else(|| nim_error::Diagnostic::message("invalid task event id"))?;

        Ok(Self(uuid::Uuid::parse_str(value)?))
    }
}

impl serde::Serialize for TaskEventId {
    fn serialize<S>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for TaskEventId {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

impl TryFrom<nim_store::TaskEventRow> for TaskEvent {
    type Error = nim_error::Diagnostic;

    fn try_from(value: nim_store::TaskEventRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            task_id: value.task_id.into(),
            name: value.name,
            content: serde_json::from_value(value.content)?,
            created_at: value.created_at,
        })
    }
}
