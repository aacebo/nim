use crate::{ArtifactAnnotation, Label, MessageAnnotation};

#[derive(Debug, Copy, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Span {
    Text { start: u32, end: u32 },
    Image { xmin: f32, ymin: f32, xmax: f32, ymax: f32 },
    Audio { start: f64, end: f64 },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AnnotationPartial {
    pub id: AnnotationId,
    #[serde(flatten)]
    pub content: AnnotationContent,
    pub spans: Vec<Span>,
    pub confidence: f32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AnnotationContent {
    Label { label: Label },
    Entity { name: String },
    Keyword { keyword: String },
}

impl TryFrom<serde_json::Value> for AnnotationPartial {
    type Error = nim_error::Diagnostic;

    fn try_from(value: serde_json::Value) -> Result<Self, Self::Error> {
        #[derive(serde::Deserialize)]
        struct Data {
            id: uuid::Uuid,
            content: AnnotationContent,
            spans: Vec<Span>,
            confidence: f32,
        }

        let value: Data = serde_json::from_value(value)?;

        Ok(Self {
            id: value.id.into(),
            content: value.content,
            spans: value.spans,
            confidence: value.confidence,
        })
    }
}

impl TryFrom<nim_store::ArtifactAnnotationRow> for AnnotationPartial {
    type Error = nim_error::Diagnostic;

    fn try_from(value: nim_store::ArtifactAnnotationRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            content: serde_json::from_value(value.content)?,
            spans: serde_json::from_value(value.spans)?,
            confidence: value.confidence,
        })
    }
}

impl From<ArtifactAnnotation> for AnnotationPartial {
    fn from(value: ArtifactAnnotation) -> Self {
        Self {
            id: value.id,
            content: value.content,
            spans: value.spans,
            confidence: value.confidence,
        }
    }
}

impl TryFrom<nim_store::MessageAnnotationRow> for AnnotationPartial {
    type Error = nim_error::Diagnostic;

    fn try_from(value: nim_store::MessageAnnotationRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id.into(),
            content: serde_json::from_value(value.content)?,
            spans: serde_json::from_value(value.spans)?,
            confidence: value.confidence,
        })
    }
}

impl From<MessageAnnotation> for AnnotationPartial {
    fn from(value: MessageAnnotation) -> Self {
        Self {
            id: value.id,
            content: value.content,
            spans: value.spans,
            confidence: value.confidence,
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AnnotationId(uuid::Uuid);

impl AnnotationId {
    pub fn new() -> Self {
        Self(uuid::Uuid::now_v7())
    }
}

impl From<uuid::Uuid> for AnnotationId {
    fn from(value: uuid::Uuid) -> Self {
        Self(value)
    }
}

impl From<AnnotationId> for uuid::Uuid {
    fn from(value: AnnotationId) -> Self {
        value.0
    }
}

impl std::fmt::Display for AnnotationId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "annotation_{}", self.0.simple())
    }
}

impl std::str::FromStr for AnnotationId {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value
            .strip_prefix("annotation_")
            .ok_or_else(|| nim_error::Diagnostic::message("invalid annotation id"))?;

        Ok(Self(uuid::Uuid::parse_str(value)?))
    }
}

impl serde::Serialize for AnnotationId {
    fn serialize<S>(&self, s: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> serde::Deserialize<'de> for AnnotationId {
    fn deserialize<D>(d: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}
