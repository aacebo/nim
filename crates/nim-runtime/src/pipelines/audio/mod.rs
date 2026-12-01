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
pub struct AudioPipelines<'a> {
    context: Context<'a>,
}

impl<'a> AudioPipelines<'a> {
    pub fn new(context: Context<'a>) -> Self {
        Self { context }
    }
}
