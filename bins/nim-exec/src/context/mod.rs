mod signal;

pub use signal::*;

use crate::Config;

#[derive(Clone)]
pub struct Context {
    span: tracing::Span,
    config: Config,
    pool: std::sync::Arc<sqlx::PgPool>,
    signals: std::sync::Arc<nim::signals::Client>,
    runtime: std::sync::Arc<nim::runtime::Runtime>,
}

impl Context {
    pub fn span(&self) -> &tracing::Span {
        &self.span
    }

    pub fn services(&self) -> nim::state::Services<'_> {
        nim::state::Services::new(&self.pool)
    }

    pub fn runtime(&self) -> &nim::runtime::Runtime {
        &self.runtime
    }

    pub fn signals(&self) -> &nim::signals::Client {
        &self.signals
    }

    pub fn into_signal(self, id: uuid::Uuid, message: nim::signals::Message) -> SignalContext {
        SignalContext::new(self, id, message)
    }
}

impl Context {
    #[tracing::instrument]
    pub async fn connect(span: tracing::Span, config: Config) -> nim::error::Result<Self> {
        let pool = std::sync::Arc::new(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(5)
                .connect(&config.database_url)
                .await?,
        );

        sqlx::migrate!("../../crates/nim-store/migrations").run(pool.as_ref()).await?;
        let signals = nim::signals::connect("exec", &config.nats_url).await?;
        let signals = std::sync::Arc::new(signals);
        let runtime = std::sync::Arc::new(
            nim::runtime::Builder::new()
                .postgres(pool.clone())
                .signals(signals.clone())
                .builtin()?
                .adapter(nim::runtime::CustomAdapter::new())?
                .try_build()?,
        );

        Ok(Self {
            span,
            config,
            pool,
            signals,
            runtime,
        })
    }
}

impl std::ops::Deref for Context {
    type Target = Config;

    fn deref(&self) -> &Self::Target {
        &self.config
    }
}
