use crate::text;

mod captions;
mod classify;
mod synthesize;
mod transcribe;

pub use captions::*;
pub use classify::*;
pub use synthesize::*;
pub use transcribe::*;

pub struct AudioPipelines<'a> {
    signals: std::sync::Arc<nim_signals::Client>,
    services: nim_state::Services<'a>,
    text: text::TextPipelines<'a>,
}

impl<'a> AudioPipelines<'a> {
    #[tracing::instrument(skip_all)]
    pub fn new(pool: &'a nim_store::PgPool, signals: std::sync::Arc<nim_signals::Client>) -> Self {
        Self {
            text: text::TextPipelines::new(pool, signals.clone()),
            signals,
            services: nim_state::Services::new(pool),
        }
    }
}
