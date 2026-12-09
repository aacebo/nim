mod artifacts;

pub use artifacts::*;

use crate::Context;

#[doc(hidden)]
pub struct Routines {
    artifacts: ArtifactRoutines,
}

impl Routines {
    pub fn new(context: Context) -> Self {
        Self {
            artifacts: ArtifactRoutines::new(context),
        }
    }

    pub fn artifacts(&self) -> &ArtifactRoutines {
        &self.artifacts
    }
}
