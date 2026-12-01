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
pub struct Pipelines<'a> {
    text: TextPipelines<'a>,

    #[cfg(feature = "audio")]
    audio: AudioPipelines<'a>,

    #[cfg(feature = "vision")]
    images: ImagePipelines<'a>,
}

impl<'a> Pipelines<'a> {
    pub fn new(context: Context<'a>) -> Self {
        Self {
            text: TextPipelines::new(context),
            #[cfg(feature = "audio")]
            audio: AudioPipelines::new(context),
            #[cfg(feature = "vision")]
            images: ImagePipelines::new(context),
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
