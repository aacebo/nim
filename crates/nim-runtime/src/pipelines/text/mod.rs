mod classify;
mod complete;
mod embeddings;
mod split;
mod summarize;

pub use classify::*;
pub use complete::*;
pub use embeddings::*;
pub use split::*;
pub use summarize::*;

use crate::Context;

#[doc(hidden)]
pub struct TextPipelines {
    context: Context,
}

impl TextPipelines {
    pub fn new(context: Context) -> Self {
        Self { context }
    }
}
