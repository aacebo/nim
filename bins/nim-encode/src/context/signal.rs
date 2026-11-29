use crate::Context;

#[derive(Clone)]
pub struct SignalContext {
    inner: Context,
    message: nim::signals::Message,
    signals: std::sync::Arc<nim::signals::SourceClient>,
}

impl SignalContext {
    pub(crate) fn new(inner: Context, source_id: uuid::Uuid, message: nim::signals::Message) -> Self {
        let signals = inner.signals.source(source_id);

        Self {
            inner,
            message,
            signals: std::sync::Arc::new(signals),
        }
    }

    pub fn strength_half_life(&self) -> chrono::TimeDelta {
        self.inner.strength_half_life
    }

    pub fn span(&self) -> &tracing::Span {
        &self.inner.span
    }

    pub fn services(&self) -> nim::state::Services<'_> {
        self.inner.services()
    }

    pub fn pipelines(&self) -> nim::pipelines::Pipelines<'_> {
        nim::pipelines::Pipelines::new(&self.inner.pool, self.inner.signals.clone())
    }

    pub fn signals(&self) -> &nim::signals::SourceClient {
        &self.signals
    }

    #[tracing::instrument(skip(self))]
    pub async fn ack(&self) -> nim::error::Result<()> {
        self.message.ack().await.map_err(nim::error::Diagnostic::message)
    }

    #[tracing::instrument(skip(self))]
    pub async fn ack_progress(&self) -> nim::error::Result<()> {
        self.message
            .ack_with(nim::signals::AckKind::Progress)
            .await
            .map_err(nim::error::Diagnostic::message)
    }

    #[tracing::instrument(skip(self))]
    pub async fn nack(&self) -> nim::error::Result<()> {
        self.message
            .ack_with(nim::signals::AckKind::Nak(Some(std::time::Duration::from_millis(1000 * 5))))
            .await
            .map_err(nim::error::Diagnostic::message)
    }
}
