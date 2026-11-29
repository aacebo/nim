#[cfg(feature = "audio")]
pub mod audio;
#[cfg(feature = "vision")]
pub mod images;
pub mod text;

#[cfg(feature = "audio")]
pub use audio::*;
#[cfg(feature = "vision")]
pub use images::*;
pub use text::*;

mod models;
mod render;
mod tasks;

pub use render::*;
pub use tasks::{TaskOptions, TaskSource};

use tasks::task_run;

pub struct Pipelines<'a> {
    text: TextPipelines<'a>,

    #[cfg(feature = "audio")]
    audio: AudioPipelines<'a>,

    #[cfg(feature = "vision")]
    images: ImagePipelines<'a>,
}

impl<'a> Pipelines<'a> {
    #[tracing::instrument(skip_all)]
    pub fn new(pool: &'a nim_store::PgPool, signals: std::sync::Arc<nim_signals::Client>) -> Self {
        Self {
            text: TextPipelines::new(pool, signals.clone()),
            #[cfg(feature = "audio")]
            audio: AudioPipelines::new(pool, signals.clone()),
            #[cfg(feature = "vision")]
            images: ImagePipelines::new(pool, signals),
        }
    }

    pub fn text(&self) -> &TextPipelines<'a> {
        &self.text
    }

    #[cfg(feature = "audio")]
    pub fn audio(&self) -> &AudioPipelines<'a> {
        &self.audio
    }

    #[cfg(feature = "vision")]
    pub fn images(&self) -> &ImagePipelines<'a> {
        &self.images
    }
}
