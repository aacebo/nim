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
pub struct TextPipelines<'a> {
    context: Context<'a>,
}

impl<'a> TextPipelines<'a> {
    pub fn new(context: Context<'a>) -> Self {
        Self { context }
    }
}
