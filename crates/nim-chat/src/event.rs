use crate::{ChatAgentMessage, Response, widgets};

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChatMessageEvent {
    pub sequence: usize,

    #[serde(flatten)]
    pub content: ChatMessageContentEvent,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatMessageContentEvent {
    Reset,
    Append { content: ChatMessageContentDelta },
    Replace { content: Vec<ChatMessageContentDelta> },
    Complete { response: Response<ChatAgentMessage> },
    Error { error: String },
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatMessageContentDelta {
    /// represents a self reflection or reasoning that
    /// is not typically rendered as message content
    Thinking {
        thinking: String,
    },

    /// plain text
    Text {
        text: String,
    },

    /// structured JSON object or array
    Json {
        json: serde_json::Value,
    },

    ToolCallStart {
        id: String,
        name: String,
    },

    ToolCallDelta {
        id: String,
        arguments: String,
    },

    ToolCallEnd {
        id: String,
    },

    /// say something using text -> speech
    Speak {
        speak: String,
    },

    /// rich ui elements that get rendered for user interaction
    Widget(widgets::Widget),
}
