use crate::ChatStringOrContentPart;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChatMessageEvent {
    pub sequence: usize,

    #[serde(flatten)]
    pub content: ChatMessageEventContent,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatMessageEventContent {
    Append { content: ChatStringOrContentPart },
    Complete,
    Error { error: String },
}
