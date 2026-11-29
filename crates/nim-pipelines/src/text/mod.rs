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

pub struct TextPipelines<'a> {
    signals: std::sync::Arc<nim_signals::Client>,
    services: nim_state::Services<'a>,
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip_all)]
    pub fn new(pool: &'a nim_store::PgPool, signals: std::sync::Arc<nim_signals::Client>) -> Self {
        Self {
            signals,
            services: nim_state::Services::new(pool),
        }
    }
}
