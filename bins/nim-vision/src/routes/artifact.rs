use heck::ToSnakeCase;
use nim::{signals::Signal, state::Artifact};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn on_created(ctx: SignalContext, signal: Signal<Artifact>) -> nim::error::Result<()> {
    let bytes = match &signal.content.content {
        nim::state::ArtifactContent::Text { text } => text.as_bytes().to_vec(),
        nim::state::ArtifactContent::File {
            path,
            size: _,
            media_type: _,
        } => tokio::fs::read(path).await?.to_vec(),
        nim::state::ArtifactContent::Resource { url, headers, .. } => {
            let mut request = reqwest::Client::new().get(url);

            for (name, value) in headers {
                request = request.header(name, value);
            }

            request.send().await?.error_for_status()?.bytes().await?.to_vec()
        }
    };

    // Extract Captions (ex. "a dog running")

    tracing::debug!("generating captions...");
    let captions = ctx
        .runtime()
        .pipelines()
        .images()
        .captions(
            &[bytes.as_slice()],
            nim::runtime::ImageCaptionsOptions {
                embedding: nim::runtime::EmbeddingOptions {
                    model: nim::ai::id("unsloth/embeddinggemma-300m")?,
                    embedding: nim::ai::EmbedOptions {
                        mode: nim::ai::EmbedMode::Document,
                        dimensions: Some(768),
                        ..Default::default()
                    },
                },
                model: nim::ai::id("microsoft/git-base")?,
                ..Default::default()
            },
        )
        .await?;

    let Some(caption) = captions.first() else {
        return Err(nim::error::Diagnostic::message(format!(
            "no captions could be generated from artifact `{}`",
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
                summary: caption.value.as_str().map(String::from),
                embedding: caption.vector.as_ref().map(|v| v.clone().into()),
                ..Default::default()
            },
        )
        .await?;

    let memory = if let Some(embedding) = caption.vector.as_deref() {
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

        if !sources.contains(&nim::state::Source::Region(nim::state::Region::Vision)) {
            sources.push(nim::state::Source::Region(nim::state::Region::Vision));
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
                sources: &[nim::state::Source::Region(nim::state::Region::Vision)],
                ..Default::default()
            })
            .await?;

        (memory, "created")
    };

    ctx.ack_progress().await?;
    ctx.services().memories().link_artifact(memory.id, signal.content.id).await?;
    tracing::debug!("classifying image...");

    let classifications = ctx
        .runtime()
        .pipelines()
        .images()
        .classify(
            &[bytes.as_slice()],
            nim::runtime::ImageClassifyOptions {
                model: nim::ai::id("google/mobilenet_v2_1.0_224")?,
                min_score: 0.2,
                limit: Some(5),
                ..Default::default()
            },
        )
        .await?;

    let mut classifications = if let Some(a) = classifications.first() {
        a.clone()
    } else {
        Default::default()
    };

    ctx.ack_progress().await?;
    tracing::debug!("extracting image regions...");

    let regions = ctx
        .runtime()
        .pipelines()
        .images()
        .classify(
            &[bytes.as_slice()],
            nim::runtime::ImageClassifyOptions {
                model: nim::ai::id("facebook/detr-resnet-50")?,
                mode: nim::ai::ClassifyMode::Regions,
                min_score: 0.2,
                limit: Some(100),
                ..Default::default()
            },
        )
        .await?;

    if let Some(regions) = regions.first().cloned() {
        classifications.extend(regions);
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

        let mut annotations = Vec::new();

        for (i, (classification, categories)) in classifications.iter().zip(&label_classifications).enumerate() {
            let spans = classification
                .spans
                .iter()
                .filter_map(nim::ai::Span::as_space)
                .map(|v| nim::state::Span::Image {
                    xmin: v.xmin,
                    ymin: v.ymin,
                    xmax: v.xmax,
                    ymax: v.ymax,
                })
                .collect::<Vec<_>>();

            let mut contents = vec![nim::state::AnnotationContent::Entity {
                name: labels[i].to_string(),
            }];

            for category in categories {
                let label = nim::state::Label::try_from_classify_label(&category.label)?;
                contents.push(nim::state::AnnotationContent::Label { label });
            }

            for content in contents {
                annotations.push((
                    content,
                    spans.clone(),
                    classification.score as f32,
                    embeddings.get(i).and_then(|a| a.vector.clone()),
                ));

                ctx.ack_progress().await?;
            }
        }

        // Calculate Memory Confidence

        let mut merged: Vec<(nim::state::AnnotationContent, Vec<nim::state::Span>, f32, Option<Vec<f32>>)> = Vec::new();

        for (content, spans, confidence, embedding) in annotations {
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
    }

    let artifact = ctx.services().artifacts().find_by_id(artifact.id).await?;
    ctx.signals().publish(format!("nim.memory.{subject}"), memory).await?;
    ctx.signals()
        .publish("nim.artifact.interpretation.completed", artifact)
        .await?;
    Ok(())
}
