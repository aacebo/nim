mod caption;
mod chat;
mod classify;
mod context;
mod embed;
pub mod models;
pub mod resources;
mod split;
mod summarize;
pub mod tasks;
pub mod types;

#[cfg(feature = "audio")]
mod synthesize;

#[cfg(feature = "audio")]
mod transcribe;

pub use caption::*;
pub use chat::*;
pub use classify::*;
pub use context::*;
pub use embed::*;
pub use models::Forward;
pub use resources::{DataSource, Repository};
pub use split::*;
pub use summarize::*;

#[cfg(feature = "audio")]
pub use synthesize::*;

#[cfg(feature = "audio")]
pub use transcribe::*;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum MediaType {
    Text,

    #[cfg(feature = "vision")]
    Image,

    #[cfg(feature = "audio")]
    Audio,
}
