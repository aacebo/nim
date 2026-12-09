mod caption;
mod chat;
mod classify;
mod embed;
mod models;
mod resources;
mod split;
mod summarize;
pub mod tasks;
mod types;

#[cfg(feature = "audio")]
mod synthesize;

#[cfg(feature = "audio")]
mod transcribe;

pub use caption::*;
pub use chat::*;
pub use classify::*;
pub use embed::*;
pub use models::*;
pub use resources::*;
pub use split::*;
pub use summarize::*;
pub use types::*;

#[cfg(feature = "audio")]
pub use synthesize::*;

#[cfg(feature = "audio")]
pub use transcribe::*;

#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaType {
    Text,

    #[cfg(feature = "vision")]
    Image,

    #[cfg(feature = "audio")]
    Audio,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MediaContent {
    pub content_type: MediaType,
    pub content: Vec<u8>,
}

impl MediaContent {
    pub fn new(content_type: MediaType, content: impl Into<Vec<u8>>) -> Self {
        Self {
            content_type,
            content: content.into(),
        }
    }
}

impl std::ops::Deref for MediaContent {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.content
    }
}
