mod captions;
mod classify;
mod synthesize;
mod transcribe;

pub use captions::*;
pub use classify::*;
pub use synthesize::*;
pub use transcribe::*;

use crate::Context;

#[doc(hidden)]
pub struct AudioPipelines {
    context: Context,
}

impl AudioPipelines {
    pub fn new(context: Context) -> Self {
        Self { context }
    }
}
