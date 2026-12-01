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

use crate::Context;

#[doc(hidden)]
pub struct Pipelines {
    text: TextPipelines,

    #[cfg(feature = "audio")]
    audio: AudioPipelines,

    #[cfg(feature = "vision")]
    images: ImagePipelines,
}

impl Pipelines {
    pub fn new(context: Context) -> Self {
        Self {
            text: TextPipelines::new(context.clone()),
            #[cfg(feature = "audio")]
            audio: AudioPipelines::new(context.clone()),
            #[cfg(feature = "vision")]
            images: ImagePipelines::new(context),
        }
    }

    pub fn text(&self) -> &TextPipelines {
        &self.text
    }

    #[cfg(feature = "audio")]
    pub fn audio(&self) -> &AudioPipelines {
        &self.audio
    }

    #[cfg(feature = "vision")]
    pub fn images(&self) -> &ImagePipelines {
        &self.images
    }
}
