use crate::{
    AnnotationContent, AnnotationId, AnnotationPartial, ContextAttribute, CountOrArray, Embedding, Span, TaskId, TaskPartial,
    Version,
};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Artifact {
    pub id: ArtifactId,
    pub version: Version,
    pub name: String,
    #[serde(flatten)]
    pub content: ArtifactContent,
    pub context: Vec<ContextAttribute>,
    pub summary: Option<String>,
    #[serde(skip)]
    pub embedding: Option<Embedding>,
    pub confidence: f32,
    pub salience: f32,
    pub strength: f32,
    pub annotations: Vec<AnnotationPartial>,
    #[serde(default)]
    pub tasks: CountOrArray<TaskPartial>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl TryFrom<nim_store::ArtifactRow> for Artifact {
    type Error = nim_error::Diagnostic;

    fn try_from(value: nim_store::ArtifactRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            version: value.version.into(),
            name: value.name,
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
pub struct ArtifactPartial {
    pub id: ArtifactId,
    pub name: String,
    #[serde(flatten)]
    pub content: ArtifactContent,
    pub summary: Option<String>,
    pub confidence: f32,
    pub salience: f32,
    pub strength: f32,
    pub created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ArtifactContent {
    Text {
        text: String,
    },
    File {
        path: std::path::PathBuf,
        size: u64,

        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_type: Option<String>,
    },
    Resource {
        url: String,
        headers: std::collections::BTreeMap<String, String>,

        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<u64>,

        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_type: Option<String>,
    },
}

impl ArtifactContent {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text { text: value.into() }
    }

    pub fn file(path: impl Into<std::path::PathBuf>, size: u64, media_type: Option<String>) -> Self {
        Self::File {
            path: path.into(),
            size,
            media_type,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text),
            _ => None,
        }
    }

    pub fn as_file(&self) -> Option<&std::path::PathBuf> {
        match self {
            Self::File { path, .. } => Some(path),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text { text } => Some(text),
            Self::File { path, .. } => path.to_str(),
            Self::Resource { url, .. } => Some(url),
        }
    }

    pub fn size(&self) -> Option<u64> {
        match self {
            Self::Text { text } => Some(text.len() as u64),
            Self::File { size, .. } => Some(*size),
            Self::Resource { size, .. } => *size,
        }
    }

    pub fn media_type(&self) -> Option<&str> {
        match self {
            Self::Text { .. } => Some("text/plain"),
            Self::File { media_type, .. } => media_type.as_deref(),
            Self::Resource { media_type, .. } => media_type.as_deref(),
        }
    }
}

impl std::fmt::Display for ArtifactContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text { text } => write!(f, "{text}"),
            Self::File { path, .. } => write!(f, "{}", path.display()),
            Self::Resource { url, .. } => write!(f, "{url}"),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ArtifactId(uuid::Uuid);

impl ArtifactId {
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}

impl From<uuid::Uuid> for ArtifactId {
    fn from(value: uuid::Uuid) -> Self {
        Self(value)
    }
}

impl From<ArtifactId> for uuid::Uuid {
    fn from(value: ArtifactId) -> Self {
        value.0
    }
}

impl std::fmt::Display for ArtifactId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "artifact_{}", self.0.simple())
    }
}

impl std::str::FromStr for ArtifactId {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value
            .strip_prefix("artifact_")
            .ok_or_else(|| nim_error::Diagnostic::message("invalid artifact id"))?;

        Ok(Self(uuid::Uuid::parse_str(value)?))
    }
}

impl serde::Serialize for ArtifactId {
    fn serialize<S>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for ArtifactId {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ArtifactAnnotation {
    pub id: AnnotationId,
    pub version: Version,
    pub artifact_id: ArtifactId,
    #[serde(flatten)]
    pub content: AnnotationContent,
    pub spans: Vec<Span>,
    pub confidence: f32,
    #[serde(skip)]
    pub embedding: Option<Embedding>,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

impl TryFrom<nim_store::ArtifactAnnotationRow> for ArtifactAnnotation {
    type Error = nim_error::Diagnostic;

    fn try_from(value: nim_store::ArtifactAnnotationRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            version: value.version.into(),
            artifact_id: value.artifact_id.into(),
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
