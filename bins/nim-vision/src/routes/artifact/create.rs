use heck::ToSnakeCase;
use nim::{signals::Signal, state::Artifact};

use crate::SignalContext;

#[tracing::instrument(skip(ctx, signal))]
pub async fn run(ctx: SignalContext, signal: Signal<Artifact>) -> nim::error::Result<()> {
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
            nim::runtime::ai::ImageCaptionsOptions {
                embedding: nim::pipelines::text::embeddings::Options {
                    model: nim::ai::models::refer("unsloth/embeddinggemma-300m")?,
                    embedding: nim::ai::EmbedOptions {
                        mode: nim::ai::EmbedMode::Document,
                        dimensions: Some(768),
                        ..Default::default()
                    },
                },
                task: nim::runtime::TaskOptions {
                    sources: vec![signal.content.id.into()],
                    ..Default::default()
                },
                model: nim::ai::models::refer("microsoft/git-base")?,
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

        (memory, "update")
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

        (memory, "create")
    };

    ctx.ack_progress().await?;
    ctx.services().artifacts().link(memory.id, signal.content.id).await?;
    tracing::debug!("classifying image...");

    let classifications = ctx
        .runtime()
        .pipelines()
        .images()
        .classify(
            &[bytes.as_slice()],
            nim::runtime::ai::ImageClassifyOptions {
                task: nim::runtime::TaskOptions {
                    sources: vec![signal.content.id.into()],
                    ..Default::default()
                },
                model: nim::ai::models::refer("google/mobilenet_v2_1.0_224")?,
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
            nim::runtime::ai::ImageClassifyOptions {
                task: nim::runtime::TaskOptions {
                    sources: vec![signal.content.id.into()],
                    ..Default::default()
                },
                model: nim::ai::models::refer("facebook/detr-resnet-50")?,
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
                nim::runtime::ai::TextEmbedOptions {
                    embedding: nim::ai::EmbedOptions {
                        mode: nim::ai::EmbedMode::Document,
                        dimensions: Some(768),
                        ..Default::default()
                    },
                    task: nim::runtime::TaskOptions {
                        sources: vec![signal.content.id.into()],
                        ..Default::default()
                    },
                    model: nim::ai::models::refer("unsloth/embeddinggemma-300m")?,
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
                nim::runtime::ai::TextClassifyOptions {
                    task: nim::runtime::TaskOptions {
                        sources: vec![signal.content.id.into()],
                        ..Default::default()
                    },
                    model: nim::ai::models::refer("valhalla/distilbart-mnli-12-3")?,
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
                    min_score: 0.2,
                    ..Default::default()
                },
            )
            .await?;

        ctx.ack_progress().await?;

        for (i, classification) in classifications.iter().enumerate() {
            let mut label_classifications = label_classifications.get(i).cloned().unwrap_or_default();
            label_classifications.sort_by(|a, b| b.score.total_cmp(&a.score));
            let label = if let Some(first) = label_classifications.first() {
                nim::state::Label::try_from_classify_label(&first.label).unwrap_or_default()
            } else {
                nim::state::Label::Unknown
            };

            let existing = ctx
                .services()
                .artifacts()
                .find_annotation_by_label(signal.content.id, label, labels[i])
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
                .filter_map(nim::ai::types::Span::as_space)
                .map(|v| nim::state::Span::Image {
                    xmin: v.xmin,
                    ymin: v.ymin,
                    xmax: v.xmax,
                    ymax: v.ymax,
                })
                .collect::<Vec<_>>();

            if let Some(existing) = &existing {
                ctx.services()
                    .artifacts()
                    .update_annotation(
                        signal.content.id,
                        existing.id,
                        nim::state::ArtifactAnnotationUpdate {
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
                    .artifacts()
                    .create_annotation(
                        signal.content.id,
                        nim::state::ArtifactAnnotationCreate {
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

        // Calculate Memory Confidence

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

    ctx.signals().publish("nim.artifact.create", artifact.clone()).await?;
    ctx.signals().publish(format!("nim.memory.{subject}"), memory).await?;
    ctx.signals().publish("nim.artifact.analyze", artifact).await?;
    Ok(())
}
