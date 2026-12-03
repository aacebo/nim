use heck::ToSnakeCase;
use nim::{
    signals::Signal,
    state::{Cursor, Message, Page},
};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_created(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    let message = signal.content;
    let content = nim::runtime::render_message_text(&ctx.services(), &message).await?;
    let artifacts = ctx
        .runtime()
        .pipelines()
        .text()
        .summarize(
            &[content.as_str()],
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

    let Some(artifact) = artifacts.first() else {
        return Err(nim::error::Diagnostic::message("message interpretation returned no summary"));
    };

    let message = ctx
        .services()
        .messages()
        .update(
            message.id,
            nim::state::MessageUpdate {
                summary: artifact.value.as_str().map(String::from),
                confidence: artifact.confidence.map(|v| v as f32),
                embedding: artifact.vector.clone(),
                ..Default::default()
            },
        )
        .await?;

    if let Some(text) = artifact.value.as_str() {
        // Named entities: people, organizations, locations
        tracing::debug!("extracting entities...");

        let classifications = ctx
            .runtime()
            .pipelines()
            .text()
            .classify(
                &[&text],
                nim::runtime::TextClassifyOptions {
                    model: nim::ai::id("dbmdz/bert-base-cased-finetuned-conll03-english")?,
                    mode: nim::ai::ClassifyMode::Regions,
                    min_score: 0.7,
                    ..Default::default()
                },
            )
            .await?;

        let mut classifications = classifications.iter().flatten().cloned().collect::<Vec<_>>();

        ctx.ack_progress().await?;
        tracing::debug!("extracting keywords...");

        let keywords = ctx
            .runtime()
            .pipelines()
            .text()
            .classify(
                &[&text],
                nim::runtime::TextClassifyOptions {
                    model: nim::ai::id("sentence-transformers/all-MiniLM-L6-v2")?,
                    mode: nim::ai::ClassifyMode::Regions,
                    min_score: 0.7,
                    ..Default::default()
                },
            )
            .await?;

        if let Some(keywords) = keywords.first().cloned() {
            classifications.extend(keywords);
        }

        ctx.ack_progress().await?;

        if !classifications.is_empty() {
            let labels = classifications.iter().map(|a| a.label.to_snake_case()).collect::<Vec<_>>();
            let labels = labels.iter().map(String::as_str).collect::<Vec<_>>();
            tracing::debug!("generating label embeddings...");
            let embeddings = ctx
                .runtime()
                .pipelines()
                .text()
                .embed(
                    &labels,
                    nim::runtime::TextEmbedOptions {
                        embedding: nim::ai::EmbedOptions {
                            mode: nim::ai::EmbedMode::Document,
                            dimensions: Some(768),
                            ..Default::default()
                        },
                        model: nim::ai::id("unsloth/embeddinggemma-300m")?,
                    },
                )
                .await?;

            ctx.ack_progress().await?;
            tracing::debug!("generating label categories...");
            let label_classifications = ctx
                .runtime()
                .pipelines()
                .text()
                .classify(
                    &labels,
                    nim::runtime::TextClassifyOptions {
                        model: nim::ai::id("valhalla/distilbart-mnli-12-3")?,
                        mode: nim::ai::ClassifyMode::Regions,
                        labels: Some(vec![
                            nim::state::Label::Entity.as_classify_label().to_string(),
                            nim::state::Label::Valence.as_classify_label().to_string(),
                            nim::state::Label::Emotion.as_classify_label().to_string(),
                            nim::state::Label::Salience.as_classify_label().to_string(),
                            nim::state::Label::Threat.as_classify_label().to_string(),
                            nim::state::Label::Reward.as_classify_label().to_string(),
                            nim::state::Label::Novelty.as_classify_label().to_string(),
                            nim::state::Label::Familiarity.as_classify_label().to_string(),
                            nim::state::Label::Confidence.as_classify_label().to_string(),
                            nim::state::Label::SelfRelevance.as_classify_label().to_string(),
                            nim::state::Label::SocialRelevance.as_classify_label().to_string(),
                            nim::state::Label::Temporal.as_classify_label().to_string(),
                            nim::state::Label::Spatial.as_classify_label().to_string(),
                        ]),
                        multi_label: true,
                        ..Default::default()
                    },
                )
                .await?;

            ctx.ack_progress().await?;

            for (i, classification) in classifications.iter().enumerate() {
                let mut label_classifications = label_classifications[i].clone();
                label_classifications.sort_by(|a, b| b.score.total_cmp(&a.score));

                let label = if let Some(first) = label_classifications.first() {
                    nim::state::Label::try_from_classify_label(&first.label).unwrap_or_default()
                } else {
                    nim::state::Label::Unknown
                };

                let existing = ctx
                    .services()
                    .messages()
                    .find_annotation_by_label(message.id, label, labels[i])
                    .await?;

                if let Some(existing) = &existing
                    && existing.confidence as f64 >= classification.score
                {
                    continue;
                }

                tracing::debug!("creating annotation [{label}] -> {}", classification.score);
                let spans = classification
                    .spans
                    .iter()
                    .filter_map(nim::ai::Span::as_offset)
                    .map(|v| nim::state::Span::Text {
                        start: v.begin,
                        end: v.end,
                    })
                    .collect::<Vec<_>>();

                if let Some(existing) = &existing {
                    ctx.services()
                        .messages()
                        .update_annotation(
                            message.id,
                            existing.id,
                            nim::state::MessageAnnotationUpdate {
                                label: Some(label),
                                text: Some(labels[i].to_string()),
                                spans: Some(spans.clone()),
                                embedding: embeddings.get(i).and_then(|a| a.vector.clone()),
                                confidence: Some(classification.score as f32),
                            },
                        )
                        .await?;
                } else {
                    ctx.services()
                        .messages()
                        .create_annotation(
                            message.id,
                            nim::state::MessageAnnotationCreate {
                                label,
                                text: labels[i].to_string(),
                                spans: &spans,
                                embedding: embeddings.get(i).and_then(|a| a.vector.as_deref()),
                                confidence: classification.score as f32,
                            },
                        )
                        .await?;
                }

                ctx.ack_progress().await?;
            }
        }
    }

    ctx.signals().publish("nim.message.updated", message.clone()).await?;
    ctx.signals().publish("nim.message.interpretation.completed", message).await?;
    Ok(())
}

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_interpretation_completed(ctx: SignalContext, signal: Signal<Message>) -> nim::error::Result<()> {
    let chat = ctx.services().chats().find_by_id(signal.content.chat_id).await?;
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
        .find_by_chat_id(chat.id, Page { cursor, limit: 20 })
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
        .pipelines()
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

    let Some(artifact) = artifacts.first() else {
        return Err(nim::error::Diagnostic::message(format!(
            "summary could be generated from artifact `{}`",
            signal.content.id
        )));
    };

    let chat = ctx
        .services()
        .chats()
        .update(
            chat.id,
            nim::state::ChatUpdate {
                summary: artifact.value.as_str().map(String::from),
                embedding: artifact.vector.clone(),
                confidence: artifact.confidence.map(|v| v as f32),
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
