pub mod aggregation;
pub mod anchor;
pub mod bioes;
pub mod zero_shot;

mod candidates;
mod keybert;
mod scorer;
mod stopwords;

use nim_chat::Chat;

use crate::{
    Caption, CaptionOptions, Classification, Classify, ClassifyMode, ClassifyOptions, Complete, Embed, EmbedOptions, Keyword,
    Model, Offset, Polarity, Span, Summarize, SummarizeOptions, TextOutput, Word,
};
#[cfg(feature = "audio")]
use crate::{Transcribe, TranscribeOptions};

/// The user-facing routines, each a presentation over one model capability.
///
/// They are free functions, not traits: a task is something you do *with* a capable model, not a
/// capability a model has. Writing them as blanket impls would also collide -- a hosted model has
/// every capability, so `impl<T: Embed> Keywords for T` conflicts with its own keyword path.
pub async fn embed(model: &Model, input: &[&[u8]]) -> nim_error::Result<Vec<Vec<f32>>> {
    model.embed(model, input).await
}

pub async fn embed_with(model: &Model, input: &[&[u8]], options: &EmbedOptions) -> nim_error::Result<Vec<Vec<f32>>> {
    options.validate()?;
    model.embed_with(model, input, options).await
}

/// KeyBERT, over any embedder -- local or hosted. Previously this only worked locally, by
/// special-casing a call into the embeddings pipeline's cache.
pub async fn keywords(model: &Model, input: &[&[u8]], top_n: usize) -> nim_error::Result<Vec<Vec<Keyword>>> {
    keybert::keywords(model, model, input, top_n).await
}

pub async fn keywords_with<E: Embed + ?Sized>(
    embedder: &E,
    model: &Model,
    input: &[&[u8]],
    top_n: usize,
) -> nim_error::Result<Vec<Vec<Keyword>>> {
    keybert::keywords(embedder, model, input, top_n).await
}

pub async fn classify(model: &Model, input: &[&[u8]], options: ClassifyOptions) -> nim_error::Result<Vec<Vec<Classification>>> {
    classify_with(model, model, input, options).await
}

async fn classify_with<C: Classify + ?Sized>(
    classifier: &C,
    model: &Model,
    input: &[&[u8]],
    options: ClassifyOptions,
) -> nim_error::Result<Vec<Vec<Classification>>> {
    options.validate()?;
    let out = classifier.classify(model, input, options.clone()).await?;

    if out.len() != input.len() {
        return Err(nim_error::Diagnostic::message(
            "classification output does not match input count",
        ));
    }

    for (classifications, input) in out.iter().zip(input) {
        for classification in classifications {
            if !classification.score.is_finite()
                || !(0.0..=1.0).contains(&classification.score)
                || options
                    .labels
                    .as_ref()
                    .is_some_and(|labels| !labels.contains(&classification.label))
            {
                return Err(nim_error::Diagnostic::message(
                    "classification returned an invalid label or score",
                ));
            }

            for span in &classification.spans {
                match span {
                    Span::Offset(offset) => {
                        let text = span.text(input)?;

                        if options.mode == ClassifyMode::Whole && (offset.begin != 0 || text.as_bytes() != *input) {
                            return Err(nim_error::Diagnostic::message(
                                "whole-text classification must span the full input",
                            ));
                        }
                    }
                    Span::Time(time) => {
                        if !time.begin.is_finite() || !time.end.is_finite() || time.begin < 0.0 || time.begin > time.end {
                            return Err(nim_error::Diagnostic::message("invalid audio time span"));
                        }
                    }
                    Span::Space(bbox) => {
                        if [bbox.xmin, bbox.ymin, bbox.xmax, bbox.ymax]
                            .iter()
                            .any(|value| !value.is_finite() || *value < 0.0)
                            || bbox.xmin > bbox.xmax
                            || bbox.ymin > bbox.ymax
                        {
                            return Err(nim_error::Diagnostic::message("invalid image bounding box"));
                        }
                    }
                }
            }
        }
    }

    Ok(out)
}

pub async fn complete(model: &Model, chat: Chat) -> nim_error::Result<nim_chat::Response<nim_chat::ChatAgentMessage>> {
    chat.validate()?;
    model.complete(model, chat).await
}

pub fn stream_complete(model: &Model, chat: Chat) -> nim_error::Result<crate::CompletionStream> {
    chat.validate()?;
    Ok(model.stream_completer()?.stream_complete(model.clone(), chat))
}

pub async fn summarize(model: &Model, input: &[&[u8]], options: SummarizeOptions) -> nim_error::Result<Vec<TextOutput>> {
    options.validate()?;
    let output = model.summarize(model, input, options).await?;

    if output.len() != input.len() {
        return Err(nim_error::Diagnostic::message("summarize output does not match input count"));
    }

    Ok(output)
}

pub async fn caption(model: &Model, input: &[&[u8]], options: CaptionOptions) -> nim_error::Result<Vec<TextOutput>> {
    options.validate()?;
    let output = model.caption(model, input, options).await?;

    if output.len() != input.len() {
        return Err(nim_error::Diagnostic::message("caption output does not match input count"));
    }

    Ok(output)
}

#[cfg(feature = "audio")]
pub async fn transcribe(model: &Model, input: &[&[u8]], options: TranscribeOptions<'_>) -> nim_error::Result<Vec<TextOutput>> {
    options.validate()?;
    let output = model.transcribe(model, input, options).await?;

    if output.len() != input.len() {
        return Err(nim_error::Diagnostic::message("transcribe output does not match input count"));
    }

    Ok(output)
}

pub fn classification(labels: &[String], index: usize, score: f64, text: &str) -> Classification {
    let sentiment = labels.len() == 2
        && labels
            .iter()
            .any(|label| matches!(label.to_lowercase().as_str(), "positive" | "pos"))
        && labels
            .iter()
            .any(|label| matches!(label.to_lowercase().as_str(), "negative" | "neg"));
    let label = &labels[index];

    Classification {
        name: String::from(if sentiment { "sentiment" } else { "classification" }),
        label: if sentiment {
            Polarity::from_label(label).as_str().to_string()
        } else {
            label.clone()
        },
        score,
        spans: vec![Span::Offset(Offset::new(0, text.chars().count() as u32))],
    }
}

pub fn decode_entities(words: Vec<Word>, text: &str, labels: &[String]) -> Vec<Classification> {
    match labels.iter().any(|label| label.starts_with("E-") || label.starts_with("S-")) {
        true => bioes::entities(words, text, 0.0),
        false => aggregation::entities(words, text),
    }
}

/// Char offsets, not byte offsets: a span is reported in the units the caller sees.
pub(crate) fn char_offset(text: &str, byte_offset: usize) -> u32 {
    let byte_offset = byte_offset.min(text.len());
    text.char_indices().take_while(|(index, _)| *index < byte_offset).count() as u32
}

pub fn response_text(content: Option<nim_chat::ChatMessageContent>) -> String {
    match content {
        Some(nim_chat::ChatMessageContent::String(text)) => text,
        Some(nim_chat::ChatMessageContent::Parts(parts)) => parts
            .into_iter()
            .filter_map(|part| match part {
                nim_chat::ChatMessageContentPart::Text { text } => Some(text),
                nim_chat::ChatMessageContentPart::Url { url } => Some(url.to_string()),
                nim_chat::ChatMessageContentPart::Json { json } => Some(json.to_string()),
                nim_chat::ChatMessageContentPart::Speak { speak } => Some(speak),
                _ => None,
            })
            .collect(),
        _ => String::new(),
    }
}
