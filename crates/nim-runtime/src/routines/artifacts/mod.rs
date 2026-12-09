mod read;

use crate::Context;

#[doc(hidden)]
pub struct ArtifactRoutines {
    context: Context,
}

impl ArtifactRoutines {
    pub fn new(context: Context) -> Self {
        Self { context }
    }
}
