use heck::ToSnakeCase;
use nim::{signals::Signal, state::Artifact};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_created(ctx: SignalContext, signal: Signal<Artifact>) -> nim::error::Result<()> {
    let text = match &signal.content.content {
        nim::state::ArtifactContent::Text { text } => text.to_lowercase(),
        nim::state::ArtifactContent::File {
            path,
            size: _,
            media_type: _,
        } => tokio::fs::read_to_string(path).await?.to_lowercase(),
        nim::state::ArtifactContent::Resource { url, headers, .. } => {
            let mut request = reqwest::Client::new().get(url);

            for (name, value) in headers {
                request = request.header(name, value);
            }

            request.send().await?.error_for_status()?.text().await?.to_lowercase()
        }
    };

    tracing::debug!("summarizing...");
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

    let Some(summary) = artifacts.first() else {
        return Err(nim::error::Diagnostic::message(format!(
            "summary could not be generated from artifact `{}`",
            signal.content.id
        )));
    };

    ctx.ack_progress().await?;
    let artifact = ctx
        .services()
        .artifacts()
        .update(
            signal.content.id,
            nim::state::ArtifactUpdate {
                summary: summary.value.as_str().map(String::from),
                embedding: summary.vector.as_ref().map(|v| v.clone().into()),
                ..Default::default()
            },
        )
        .await?;

    let memory = if let Some(embedding) = summary.vector.as_deref() {
        ctx.services()
            .search()
            .memories(
                embedding,
                nim::store::MemoryFilter {
                    ty: Some(nim::state::MemoryType::Working.to_string()),
                    limit: Some(10),
                    min_score: Some(0.2),
                    ..Default::default()
                },
            )
            .await?
            .first()
            .cloned()
            .map(|v| v.into_inner())
    } else {
        None
    };

    let (mut memory, subject) = if let Some(v) = memory {
        tracing::debug!("updating existing memory...");
        let mut sources = v.sources;

        if !sources.contains(&nim::state::Source::Region(nim::state::Region::Text)) {
            sources.push(nim::state::Source::Region(nim::state::Region::Text));
        }

        let memory = ctx
            .services()
            .memories()
            .update(
                v.id,
                nim::state::MemoryUpdate {
                    sources: Some(&sources),
                    ..Default::default()
                },
            )
            .await?;

        (memory, "updated")
    } else {
        tracing::debug!("creating new memory...");
        let memory = ctx
            .services()
            .memories()
            .create(nim::state::MemoryCreate {
                ty: nim::state::MemoryType::Working,
                sources: &[nim::state::Source::Region(nim::state::Region::Text)],
                ..Default::default()
            })
            .await?;

        (memory, "created")
    };

    ctx.ack_progress().await?;
    ctx.services().memories().link_artifact(memory.id, signal.content.id).await?;

    let mut pending_annotations = Vec::new();
    tracing::debug!("generating label categories...");

    let categories = ctx
        .runtime()
        .pipelines()
        .text()
        .classify(
            &[text.as_str()],
            nim::runtime::TextClassifyOptions {
                model: nim::ai::id("valhalla/distilbart-mnli-12-3")?,
                mode: nim::ai::ClassifyMode::Whole,
                groups: vec![
                    nim::runtime::LabelGroup {
                        labels: Some(vec![
                            nim::state::ComplexityLabel::Low.as_classify_label().to_string(),
                            nim::state::ComplexityLabel::High.as_classify_label().to_string(),
                        ]),
                        min_score: 0.7,
                        hypothesis: Some(nim::state::ComplexityLabel::hypothesis().to_string()),
                        ..Default::default()
                    },
                    nim::runtime::LabelGroup {
                        labels: Some(vec![
                            nim::state::DimensionLabel::Spatial.as_classify_label().to_string(),
                            nim::state::DimensionLabel::Temporal.as_classify_label().to_string(),
                        ]),
                        min_score: 0.7,
                        hypothesis: Some(nim::state::DimensionLabel::hypothesis().to_string()),
                        ..Default::default()
                    },
                    nim::runtime::LabelGroup {
                        labels: Some(vec![
                            nim::state::EmotionLabel::Sad.as_classify_label().to_string(),
                            nim::state::EmotionLabel::Angry.as_classify_label().to_string(),
                            nim::state::EmotionLabel::Happy.as_classify_label().to_string(),
                        ]),
                        min_score: 0.7,
                        hypothesis: Some(nim::state::EmotionLabel::hypothesis().to_string()),
                        ..Default::default()
                    },
                    nim::runtime::LabelGroup {
                        labels: Some(vec![
                            nim::state::EntityLabel::Person.as_classify_label().to_string(),
                            nim::state::EntityLabel::Organization.as_classify_label().to_string(),
                            nim::state::EntityLabel::Animal.as_classify_label().to_string(),
                            nim::state::EntityLabel::Place.as_classify_label().to_string(),
                            nim::state::EntityLabel::Object.as_classify_label().to_string(),
                        ]),
                        min_score: 0.7,
                        hypothesis: Some(nim::state::EntityLabel::hypothesis().to_string()),
                        ..Default::default()
                    },
                    nim::runtime::LabelGroup {
                        labels: Some(vec![
                            nim::state::SentimentLabel::Negative.as_classify_label().to_string(),
                            nim::state::SentimentLabel::Positive.as_classify_label().to_string(),
                        ]),
                        min_score: 0.7,
                        hypothesis: Some(nim::state::SentimentLabel::hypothesis().to_string()),
                        ..Default::default()
                    },
                ],
            },
        )
        .await?;

    ctx.ack_progress().await?;

    let categories = categories.into_iter().flatten().collect::<Vec<_>>();

    if !categories.is_empty() {
        let embeddings = ctx
            .runtime()
            .pipelines()
            .text()
            .embed(
                &[text.as_str()],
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

        for category in categories {
            let label = nim::state::Label::try_from_classify_label(&category.label)?;
            let annotation_content = nim::state::AnnotationContent::Label { label };
            let spans = category
                .spans
                .iter()
                .filter_map(nim::ai::Span::as_offset)
                .map(|v| nim::state::Span::Text {
                    start: v.begin,
                    end: v.end,
                })
                .collect::<Vec<_>>();

            pending_annotations.push((
                annotation_content,
                spans,
                category.score as f32,
                embeddings.first().and_then(|a| a.vector.clone()),
            ));

            ctx.ack_progress().await?;
        }
    }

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
                groups: vec![nim::runtime::LabelGroup {
                    min_score: 0.4,
                    ..Default::default()
                }],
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
                groups: vec![nim::runtime::LabelGroup {
                    min_score: 0.4,
                    ..Default::default()
                }],
            },
        )
        .await?;

    classifications.extend(keywords.into_iter().flatten());

    ctx.ack_progress().await?;

    let mut annotations: Vec<(nim::state::AnnotationContent, String, Vec<nim::state::Span>, f64)> = Vec::new();

    for classification in classifications {
        for span in &classification.spans {
            let nim::ai::Span::Offset(offset) = span else {
                continue;
            };

            let annotation_content = if classification.name == "entity" {
                nim::state::AnnotationContent::Entity {
                    name: span.text(text.as_bytes())?.to_string(),
                }
            } else {
                nim::state::AnnotationContent::Keyword {
                    keyword: classification.label.to_snake_case(),
                }
            };

            let value = match &annotation_content {
                nim::state::AnnotationContent::Entity { name } => name.as_str(),
                nim::state::AnnotationContent::Keyword { keyword } => keyword.as_str(),
                _ => unreachable!(),
            };

            let span = nim::state::Span::Text {
                start: offset.begin,
                end: offset.end,
            };

            if let Some((_, _, spans, score)) = annotations
                .iter_mut()
                .find(|(content, _, _, _)| *content == annotation_content)
            {
                if !spans.contains(&span) {
                    spans.push(span);
                }

                *score = f64::max(*score, classification.score);
            } else {
                annotations.push((
                    annotation_content.clone(),
                    value.to_string(),
                    vec![span],
                    classification.score,
                ));
            }
        }
    }

    if !annotations.is_empty() {
        let values = annotations.iter().map(|(_, value, _, _)| value.as_str()).collect::<Vec<_>>();
        tracing::debug!("generating annotation embeddings...");
        let embeddings = ctx
            .runtime()
            .pipelines()
            .text()
            .embed(
                &values,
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

        for (i, (annotation_content, _, spans, score)) in annotations.into_iter().enumerate() {
            pending_annotations.push((
                annotation_content,
                spans,
                score as f32,
                embeddings.get(i).and_then(|a| a.vector.clone()),
            ));

            ctx.ack_progress().await?;
        }
    }

    let mut merged: Vec<(nim::state::AnnotationContent, Vec<nim::state::Span>, f32, Option<Vec<f32>>)> = Vec::new();

    for (content, spans, confidence, embedding) in pending_annotations {
        if let Some((_, existing_spans, existing_confidence, existing_embedding)) =
            merged.iter_mut().find(|(existing, _, _, _)| *existing == content)
        {
            for span in spans {
                if !existing_spans.contains(&span) {
                    existing_spans.push(span);
                }
            }

            if confidence > *existing_confidence {
                *existing_confidence = confidence;
                *existing_embedding = embedding;
            }
        } else {
            let mut unique_spans = Vec::new();

            for span in spans {
                if !unique_spans.contains(&span) {
                    unique_spans.push(span);
                }
            }

            merged.push((content, unique_spans, confidence, embedding));
        }
    }

    for (content, spans, confidence, embedding) in merged {
        let existing = ctx
            .services()
            .artifacts()
            .find_annotation_by_content(signal.content.id, &content)
            .await?;

        if let Some(existing) = existing {
            let mut merged_spans = existing.spans.clone();

            for span in spans {
                if !merged_spans.contains(&span) {
                    merged_spans.push(span);
                }
            }

            let higher_confidence = confidence > existing.confidence;

            if merged_spans != existing.spans || higher_confidence {
                ctx.services()
                    .artifacts()
                    .update_annotation(
                        signal.content.id,
                        existing.id,
                        nim::state::ArtifactAnnotationUpdate {
                            spans: Some(merged_spans),
                            confidence: higher_confidence.then_some(confidence),
                            embedding: if higher_confidence { embedding } else { None },
                            ..Default::default()
                        },
                    )
                    .await?;
            }
        } else {
            ctx.services()
                .artifacts()
                .create_annotation(
                    signal.content.id,
                    nim::state::ArtifactAnnotationCreate {
                        content,
                        spans: &spans,
                        confidence,
                        embedding: embedding.as_deref(),
                    },
                )
                .await?;
        }

        ctx.ack_progress().await?;
    }

    let annotations = ctx.services().artifacts().find_annotations(signal.content.id).await?;
    let confidence = annotations.iter().map(|a| a.confidence).max_by(f32::total_cmp);

    memory = ctx
        .services()
        .memories()
        .update(
            memory.id,
            nim::state::MemoryUpdate {
                confidence,
                ..Default::default()
            },
        )
        .await?;

    let artifact = ctx.services().artifacts().find_by_id(artifact.id).await?;
    ctx.signals().publish(format!("nim.memory.{subject}"), memory).await?;
    ctx.signals()
        .publish("nim.artifact.interpretation.completed", artifact)
        .await?;
    Ok(())
}
