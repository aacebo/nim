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
        .with(nim::signals::trace::layer("nim-encode"))
        .with(
            tracing_subscriber::filter::Targets::new()
                .with_target("nim_encode", tracing::Level::INFO)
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
    let mut memories = tokio::spawn(memories(ctx.clone(), receiver.clone()));
    let mut artifacts = tokio::spawn(artifacts(ctx.clone(), receiver.clone()));
    let mut messages = tokio::spawn(messages(ctx.clone(), receiver.clone()));
    let mut chats = tokio::spawn(chats(ctx, receiver));

    tokio::select! {
        result = &mut memories => {
            artifacts.abort();
            messages.abort();
            chats.abort();
            let _ = tokio::join!(artifacts, messages, chats);
            result?
        }
        result = &mut artifacts => {
            memories.abort();
            messages.abort();
            chats.abort();
            let _ = tokio::join!(memories, messages, chats);
            result?
        }
        result = &mut messages => {
            memories.abort();
            artifacts.abort();
            chats.abort();
            let _ = tokio::join!(memories, artifacts, chats);
            result?
        }
        result = &mut chats => {
            memories.abort();
            artifacts.abort();
            messages.abort();
            let _ = tokio::join!(memories, artifacts, messages);
            result?
        }
        result = stop() => {
            let _ = shutdown.send(true);
            let (memories, artifacts, messages, chats) = tokio::join!(memories, artifacts, messages, chats);
            memories??;
            artifacts??;
            messages??;
            chats??;
            result
        }
    }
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

#[tracing::instrument(skip(ctx, shutdown))]
async fn memories(ctx: Context, mut shutdown: tokio::sync::watch::Receiver<bool>) -> nim::error::Result<()> {
    let mut memories = ctx.signals().subscribe("nim.memory.>").await?;

    loop {
        let req = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            req = memories.next() => req,
        };

        let Some(req) = req else {
            break;
        };

        let (message, signal, span) = req?;
        let res: nim::error::Result<()> = async {
            let subject = message.subject.to_string();
            let ctx = ctx.clone().into_signal(signal.id, message);

            tracing::info!("[{subject}] -> processing...");

            let res = match subject.as_str() {
                "nim.memory.evaluation.started" => Some(
                    tokio::spawn(routes::memory::on_evaluation_started(ctx.clone(), signal.to_signal()?).in_current_span())
                        .await?,
                ),
                "nim.memory.recall.completed" => Some(
                    tokio::spawn(routes::memory::on_recall_completed(ctx.clone(), signal.to_signal()?).in_current_span()).await?,
                ),
                _ => None,
            };

            match (subject.as_str(), res) {
                (_, Some(Ok(_))) => {
                    tracing::info!("[{subject}.success] -> complete");
                    ctx.ack().await?
                }
                ("nim.memory.evaluation.started", Some(Err(err))) => {
                    ctx.signals().publish("nim.memory.evaluation.failed", &signal.content).await?;
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                (_, Some(Err(err))) => {
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                (_, None) => {
                    tracing::info!("[{subject}.success] -> ignored");
                    ctx.ack().await?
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

#[tracing::instrument(skip(ctx, shutdown))]
async fn artifacts(ctx: Context, mut shutdown: tokio::sync::watch::Receiver<bool>) -> nim::error::Result<()> {
    let mut artifacts = ctx.signals().subscribe("nim.artifact.>").await?;

    loop {
        let req = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            req = artifacts.next() => req,
        };

        let Some(req) = req else {
            break;
        };

        let (message, signal, span) = req?;
        let res: nim::error::Result<()> = async {
            let subject = message.subject.to_string();
            let ctx = ctx.clone().into_signal(signal.id, message);

            tracing::info!("[{subject}] -> processing...");

            let res = match subject.as_str() {
                "nim.artifact.interpretation.completed" => {
                    ctx.signals()
                        .publish("nim.artifact.evaluation.started", &signal.content)
                        .await?;
                    Some(
                        tokio::spawn(
                            routes::artifact::on_interpretation_completed(ctx.clone(), signal.to_signal()?).in_current_span(),
                        )
                        .await?,
                    )
                }
                "nim.artifact.evaluation.completed" => Some(
                    tokio::spawn(routes::artifact::on_evaluation_completed(ctx.clone(), signal.to_signal()?).in_current_span())
                        .await?,
                ),
                _ => None,
            };

            match (subject.as_str(), res) {
                (_, Some(Ok(_))) => {
                    tracing::info!("[{subject}.success] -> complete");
                    ctx.ack().await?
                }
                ("nim.artifact.interpretation.completed", Some(Err(err))) => {
                    ctx.signals()
                        .publish("nim.artifact.evaluation.failed", &signal.content)
                        .await?;
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                (_, Some(Err(err))) => {
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                (_, None) => {
                    tracing::info!("[{subject}.success] -> ignored");
                    ctx.ack().await?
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

#[tracing::instrument(skip(ctx, shutdown))]
async fn messages(ctx: Context, mut shutdown: tokio::sync::watch::Receiver<bool>) -> nim::error::Result<()> {
    let mut events = ctx.signals().subscribe("nim.message.>").await?;

    loop {
        let req = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            req = events.next() => req,
        };

        let Some(req) = req else {
            break;
        };

        let (message, signal, span) = req?;
        let res: nim::error::Result<()> = async {
            let subject = message.subject.to_string();
            let ctx = ctx.clone().into_signal(signal.id, message);

            tracing::info!("[{subject}] -> processing...");

            let res = match subject.as_str() {
                "nim.message.interpretation.completed" => {
                    ctx.signals()
                        .publish("nim.message.evaluation.started", &signal.content)
                        .await?;
                    Some(
                        tokio::spawn(
                            routes::message::on_interpretation_completed(ctx.clone(), signal.to_signal()?).in_current_span(),
                        )
                        .await?,
                    )
                }
                "nim.message.evaluation.completed" => Some(
                    tokio::spawn(routes::message::on_evaluation_completed(ctx.clone(), signal.to_signal()?).in_current_span())
                        .await?,
                ),
                _ => None,
            };

            match (subject.as_str(), res) {
                (_, Some(Ok(_))) => {
                    tracing::info!("[{subject}.success] -> complete");
                    ctx.ack().await?
                }
                ("nim.message.interpretation.completed", Some(Err(err))) => {
                    ctx.signals()
                        .publish("nim.message.evaluation.failed", &signal.content)
                        .await?;
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                (_, Some(Err(err))) => {
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                (_, None) => {
                    tracing::info!("[{subject}.success] -> ignored");
                    ctx.ack().await?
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

#[tracing::instrument(skip(ctx, shutdown))]
async fn chats(ctx: Context, mut shutdown: tokio::sync::watch::Receiver<bool>) -> nim::error::Result<()> {
    let mut events = ctx.signals().subscribe("nim.chat.>").await?;

    loop {
        let req = tokio::select! {
            biased;
            _ = shutdown.changed() => break,
            req = events.next() => req,
        };

        let Some(req) = req else {
            break;
        };

        let (message, signal, span) = req?;
        let res: nim::error::Result<()> = async {
            let subject = message.subject.to_string();
            let ctx = ctx.clone().into_signal(signal.id, message);

            tracing::info!("[{subject}] -> processing...");

            let res = match subject.as_str() {
                "nim.chat.evaluation.started" => Some(
                    tokio::spawn(routes::chat::on_evaluation_started(ctx.clone(), signal.to_signal()?).in_current_span()).await?,
                ),
                "nim.chat.evaluation.completed" => Some(
                    tokio::spawn(routes::chat::on_evaluation_completed(ctx.clone(), signal.to_signal()?).in_current_span())
                        .await?,
                ),
                "nim.chat.summarization.started" => Some(
                    tokio::spawn(routes::chat::on_summarization_started(ctx.clone(), signal.to_signal()?).in_current_span())
                        .await?,
                ),
                _ => None,
            };

            match (subject.as_str(), res) {
                (_, Some(Ok(_))) => {
                    tracing::info!("[{subject}.success] -> complete");
                    ctx.ack().await?
                }
                ("nim.chat.evaluation.started", Some(Err(err))) => {
                    ctx.signals().publish("nim.chat.evaluation.failed", &signal.content).await?;
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                ("nim.chat.summarization.started", Some(Err(err))) => {
                    ctx.signals()
                        .publish("nim.chat.summarization.failed", &signal.content)
                        .await?;
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                (_, Some(Err(err))) => {
                    tracing::Span::current().record("otel.status_code", "ERROR");
                    tracing::error!("[{subject}.error] -> {err}");
                    ctx.nack().await?
                }
                (_, None) => {
                    tracing::info!("[{subject}.success] -> ignored");
                    ctx.ack().await?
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
