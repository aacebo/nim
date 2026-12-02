use nim::{
    signals::Signal,
    state::{Artifact, Memory},
};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn run(ctx: SignalContext, signal: Signal<Artifact>) -> nim::error::Result<()> {
    let memories = ctx.services().memories().find_by_artifact_id(signal.content.id).await?;

    for memory in memories {
        ctx.signals().publish("nim.memory.evaluation.started", &memory).await?;

        if let Err(error) = evaluate(&ctx, &memory).await {
            ctx.signals().publish("nim.memory.evaluation.failed", &memory).await?;
            return Err(error);
        }
    }

    Ok(())
}

async fn evaluate(ctx: &SignalContext, memory: &Memory) -> nim::error::Result<()> {
    let artifacts = ctx.services().artifacts().find_by_memory_id(memory.id).await?;
    let confidence = artifacts
        .iter()
        .map(|a| {
            if a.confidence.is_finite() {
                a.confidence.clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
        .fold(0.0_f32, f32::max);
    let salience = artifacts
        .iter()
        .map(|a| {
            if a.salience.is_finite() {
                a.salience.clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
        .fold(0.0_f32, f32::max);
    let initial_strength = 1.0 + 6.0 * salience.clamp(0.0, 1.0);
    let summary = artifacts
        .iter()
        .filter_map(|a| a.summary.clone())
        .collect::<Vec<_>>()
        .join("\n");
    let summary = ctx
        .runtime()
        .pipelines()
        .text()
        .summarize(
            &[&summary],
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

    let memory = ctx
        .services()
        .memories()
        .update(
            memory.id,
            nim::state::MemoryUpdate {
                summary: summary.first().and_then(|v| v.value.as_str().map(ToString::to_string)),
                embedding: summary.first().and_then(|v| v.vector.as_ref().map(|v| v.clone().into())),
                confidence: Some(confidence),
                salience: Some(salience),
                strength: Some(initial_strength),
                ..Default::default()
            },
        )
        .await?;

    ctx.signals().publish("nim.memory.updated", memory.clone()).await?;
    ctx.signals().publish("nim.memory.evaluation.completed", memory).await?;
    Ok(())
}
