mod captions;
mod classify;

pub use captions::*;
pub use classify::*;

use crate::Context;

#[doc(hidden)]
pub struct ImagePipelines<'a> {
    context: Context<'a>,
}

impl<'a> ImagePipelines<'a> {
    pub fn new(context: Context<'a>) -> Self {
        Self { context }
    }
}
