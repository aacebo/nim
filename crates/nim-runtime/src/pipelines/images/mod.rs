mod captions;
mod classify;

pub use captions::*;
pub use classify::*;

use crate::Context;

#[doc(hidden)]
pub struct ImagePipelines {
    context: Context,
}

impl ImagePipelines {
    pub fn new(context: Context) -> Self {
        Self { context }
    }
}
