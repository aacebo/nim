use nim::{signals::Signal, state::Message};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_interpretation_completed(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    let message = evaluate(&ctx, &signal.content).await?;
    ctx.signals().publish("nim.message.evaluation.completed", message).await?;
    Ok(())
}

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_evaluation_completed(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    let chat = ctx.services().chats().find_by_id(signal.content.chat_id).await?;
    ctx.signals().publish("nim.chat.evaluation.started", chat).await?;
    Ok(())
}

#[tracing::instrument(skip(ctx, message))]
async fn evaluate(ctx: &SignalContext, message: &Message) -> nim::error::Result<Message> {
    let annotations = ctx.services().messages().find_annotations(message.id).await?;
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
        .map(|annotation| {
            let confidence = if annotation.confidence.is_finite() {
                annotation.confidence.clamp(0.0, 1.0)
            } else {
                0.0
            };

            confidence
                * match &annotation.content {
                    nim::state::AnnotationContent::Label { label } => label.label_multiplier(),
                    _ => 0.0,
                }
        })
        .fold(0.0_f32, f32::max);

    ctx.services()
        .messages()
        .update(
            message.id,
            nim::state::MessageUpdate {
                confidence: Some(confidence),
                salience: Some(salience),
                strength: Some(1.0 + 6.0 * salience.clamp(0.0, 1.0)),
                ..Default::default()
            },
        )
        .await
}
