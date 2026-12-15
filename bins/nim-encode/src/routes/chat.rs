use nim::{
    signals::Signal,
    state::{Chat, Cursor, Page},
};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_evaluation_started(ctx: SignalContext, signal: Signal<Chat>) -> nim::error::Result<()> {
    let chat = evaluate(&ctx, &signal.content).await?;
    ctx.signals().publish("nim.chat.evaluation.completed", chat).await?;
    Ok(())
}

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_evaluation_completed(ctx: SignalContext, signal: Signal<Chat>) -> nim::error::Result<()> {
    ctx.signals()
        .publish("nim.chat.summarization.started", &signal.content)
        .await?;

    let memories = ctx.services().memories().find_by_chat_id(signal.content.id).await?;

    for memory in memories {
        ctx.signals().publish("nim.memory.evaluation.started", &memory).await?;
    }

    Ok(())
}

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_summarization_started(ctx: SignalContext, signal: Signal<Chat>) -> nim::error::Result<()> {
    let chat = ctx.services().chats().find_by_id(signal.content.id).await?;
    let cursor = chat
        .last_analyzed_id
        .zip(chat.last_analyzed_at)
        .map(|(id, timestamp)| Cursor {
            id: id.into(),
            timestamp,
        });
    let messages = ctx
        .services()
        .messages()
        .find_by_chat_id(
            chat.id,
            Page {
                cursor,
                limit: 20,
                direction: nim::state::Direction::Desc,
            },
        )
        .await?;
    let mut summaries = Vec::new();

    if let Some(summary) = &chat.summary {
        summaries.push(summary.clone());
    }

    let mut last_analyzed = None;

    for message in &messages {
        let Some(summary) = message.summary.as_deref().filter(|summary| !summary.trim().is_empty()) else {
            break;
        };

        summaries.push(summary.to_string());
        last_analyzed = Some((message.id, message.created_at));
    }

    let Some((last_analyzed_id, last_analyzed_at)) = last_analyzed else {
        ctx.signals().publish("nim.chat.summarization.completed", chat).await?;
        return Ok(());
    };

    let text = summaries.join("\n");
    let artifacts = ctx
        .runtime()
        .pipelines()?
        .text()
        .summarize(
            &[&text],
            nim::runtime::TextSummarizeOptions {
                embedding: nim::runtime::EmbeddingOptions {
                    model: nim::ai::id("unsloth/embeddinggemma-300m")?,
                    embedding: nim::ai::EmbedOptions {
                        mode: nim::ai::EmbedMode::Document,
                        dimensions: Some(768),
                        ..Default::default()
                    },
                },
                model: nim::ai::id("Qwen/Qwen2.5-1.5B-Instruct-GGUF")?,
                ..Default::default()
            },
        )
        .await?;

    let Some(summary) = artifacts.first() else {
        return Err(nim::error::Diagnostic::message(format!(
            "summary could be generated from chat `{}`",
            signal.content.id
        )));
    };

    let chat = ctx
        .services()
        .chats()
        .update(
            chat.id,
            nim::state::ChatUpdate {
                summary: summary.value.as_str().map(String::from),
                embedding: summary.vector.clone(),
                confidence: summary.confidence.map(|v| v as f32),
                last_analyzed_id: Some(last_analyzed_id),
                last_analyzed_at: Some(last_analyzed_at),
                ..Default::default()
            },
        )
        .await?;

    ctx.signals().publish("nim.chat.updated", chat.clone()).await?;
    ctx.signals().publish("nim.chat.summarization.completed", chat).await?;
    Ok(())
}

#[tracing::instrument(skip(ctx, chat))]
async fn evaluate(ctx: &SignalContext, chat: &nim::state::Chat) -> nim::error::Result<nim::state::Chat> {
    let mut cursor = None;
    let mut salience = 0.0_f32;

    loop {
        let messages = ctx
            .services()
            .messages()
            .find_by_chat_id(
                chat.id,
                Page {
                    cursor,
                    limit: 100,
                    direction: nim::state::Direction::Desc,
                },
            )
            .await?;

        for message in messages.data {
            if message.salience.is_finite() {
                salience = salience.max(message.salience.clamp(0.0, 1.0));
            }
        }

        cursor = messages.next;

        if cursor.is_none() {
            break;
        }

        ctx.ack_progress().await?;
    }

    ctx.services()
        .chats()
        .update(
            chat.id,
            nim::state::ChatUpdate {
                salience: Some(salience),
                strength: Some(1.0 + 6.0 * salience),
                ..Default::default()
            },
        )
        .await
}
