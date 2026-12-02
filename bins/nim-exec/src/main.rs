mod config;
mod context;
mod routes;

pub use config::*;
pub use context::*;

use futures_util::StreamExt;
use nim::signals::ToSignal;
use tracing::Instrument;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> nim::error::Result<()> {
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().json())
        .with(nim::signals::trace::layer("nim-exec"))
        .with(
            tracing_subscriber::filter::Targets::new()
                .with_target("nim_exec", tracing::Level::INFO)
                .with_target("nim_models", tracing::Level::INFO)
                .with_target("nim_ai", tracing::Level::INFO)
                .with_target("nim_state", tracing::Level::INFO)
                .with_target("nim_signals", tracing::Level::INFO),
        )
        .init();

    let span = tracing::Span::current();
    let config = Config::load()?;
    let ctx = Context::connect(span, config).await?;

    start().await?;

    let (shutdown, receiver) = tokio::sync::watch::channel(false);
    let worker = messages(ctx, receiver);
    tokio::pin!(worker);

    tokio::select! {
        result = &mut worker => result,
        result = stop() => {
            let _ = shutdown.send(true);
            worker.await?;
            result
        }
    }
}

#[tracing::instrument(skip(ctx, shutdown))]
async fn messages(ctx: Context, mut shutdown: tokio::sync::watch::Receiver<bool>) -> nim::error::Result<()> {
    let mut messages = ctx.signals().subscribe("nim.message.interpretation.completed").await?;

    loop {
        let req = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            req = messages.next() => req,
        };

        let Some(req) = req else {
            break;
        };

        let (message, signal, span) = req?;
        let res: nim::error::Result<()> = async {
            let subject = message.subject.to_string();
            let ctx = ctx.clone().into_signal(signal.id, message);

            tracing::info!("[{subject}] -> processing...");

            let signal: nim::signals::Signal<nim::state::Message> = signal.to_signal()?;

            if !matches!(&signal.content.content, nim::chat::ChatMessage::User(_)) {
                ctx.ack().await?;
                return Ok(());
            }

            let res = routes::message::interpretation::completed::run(ctx.clone(), signal.clone())
                .in_current_span()
                .await;

            match res {
                Ok(_) => {
                    tracing::info!("[{subject}.success] -> complete");
                    ctx.ack().await?
                }
                Err(err) => {
                    ctx.signals().publish("nim.message.response.failed", &signal.content).await?;
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
            };

            Ok(())
        }
        .instrument(span.clone())
        .await;

        if res.is_err() {
            span.record("otel.status_code", "ERROR");
        }

        res?;
    }

    Ok(())
}

#[tracing::instrument]
async fn start() -> nim::error::Result<()> {
    tracing::info!("listening...");
    Ok(())
}

#[tracing::instrument]
async fn stop() -> nim::error::Result<()> {
    let ctrl_c = async {
        if let Err(error) = tokio::signal::ctrl_c().await {
            tracing::error!(%error, "failed to listen for Ctrl-C");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(error) => tracing::error!(%error, "failed to listen for SIGTERM"),
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }

    tracing::info!("shutdown signal received");
    Ok(())
}
