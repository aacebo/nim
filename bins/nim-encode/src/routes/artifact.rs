use nim::{signals::Signal, state::Artifact};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_evaluation_completed(ctx: SignalContext, signal: Signal<Artifact>) -> nim::error::Result<()> {
    let memories = ctx.services().memories().find_by_artifact_id(signal.content.id).await?;

    for memory in memories {
        ctx.signals().publish("nim.memory.evaluation.started", &memory).await?;
    }

    Ok(())
}

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_interpretation_completed(ctx: SignalContext, signal: Signal<Artifact>) -> nim::error::Result<()> {
    let annotations = ctx.services().artifacts().find_annotations(signal.content.id).await?;
    let confidence = annotations
        .iter()
        .map(|a| {
            if a.confidence.is_finite() {
                a.confidence.clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
        .fold(0.0_f32, f32::max);
    let salience = annotations
        .iter()
        .map(|a| {
            let confidence = if a.confidence.is_finite() {
                a.confidence.clamp(0.0, 1.0)
            } else {
                0.0
            };

            confidence
                * match &a.content {
                    nim::state::AnnotationContent::Label { label } => label.label_multiplier(),
                    _ => 0.0,
                }
        })
        .fold(0.0_f32, f32::max);

    let initial_strength = 1.0 + 6.0 * salience.clamp(0.0, 1.0);
    let artifact = ctx
        .services()
        .artifacts()
        .update(
            signal.content.id,
            nim::state::ArtifactUpdate {
                confidence: Some(confidence),
                salience: Some(salience),
                strength: Some(initial_strength),
                ..Default::default()
            },
        )
        .await?;

    ctx.signals().publish("nim.artifact.evaluation.completed", artifact).await?;
    Ok(())
}
