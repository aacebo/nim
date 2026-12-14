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
    let mut messages = ctx
        .signals()
        .subscribe_many(&["nim.message.interpretation.completed", "nim.message.response.retry"])
        .await?;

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

            let valid = match subject.as_str() {
                "nim.message.interpretation.completed" => matches!(&signal.content.content, nim::chat::ChatMessage::User(_)),
                "nim.message.response.retry" => matches!(&signal.content.content, nim::chat::ChatMessage::Agent(_)),
                _ => false,
            };

            if !valid {
                ctx.ack().await?;
                return Ok(());
            }

            let work = async {
                match subject.as_str() {
                    "nim.message.interpretation.completed" => {
                        routes::message::on_interpretation_completed(ctx.clone(), signal.clone())
                            .in_current_span()
                            .await
                    }
                    "nim.message.response.retry" => {
                        routes::message::on_response_retry(ctx.clone(), signal.clone())
                            .in_current_span()
                            .await
                    }
                    _ => {
                        ctx.ack().await?;
                        Ok(())
                    }
                }
            };

            tokio::pin!(work);
            let mut progress = tokio::time::interval(std::time::Duration::from_secs(60));
            progress.tick().await;

            let res = loop {
                tokio::select! {
                    result = &mut work => break result,
                    _ = progress.tick() => ctx.ack_progress().await?,
                }
            };

            match res {
                Ok(_) => {
                    tracing::info!("[{subject}.success] -> complete");
                    ctx.ack().await?
                }
                Err(err) => {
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
