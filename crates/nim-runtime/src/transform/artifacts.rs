use nim_state::{Artifact, ArtifactContent, ArtifactPartial};

use crate::{Context, Transform};

impl Transform<nim_chat::Document> for ArtifactPartial {
    type Error = nim_error::Diagnostic;
    type Context = Context;

    fn transform<'a>(
        &'a self,
        _ctx: &'a Self::Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::Document>> + Send + 'a>> {
        Box::pin(async move {
            let mut extra = std::collections::BTreeMap::new();
            let content = match &self.content {
                ArtifactContent::Text { text } => text.clone(),
                _ => self.summary.clone().unwrap_or_else(|| self.content.to_string()),
            };

            let mime_type = match &self.content {
                ArtifactContent::Text { .. } => None,
                ArtifactContent::File { media_type, .. } | ArtifactContent::Resource { media_type, .. } => media_type.clone(),
            };

            extra.insert("confidence".to_string(), serde_json::json!(self.confidence));
            extra.insert("salience".to_string(), serde_json::json!(self.salience));
            extra.insert("strength".to_string(), serde_json::json!(self.strength));

            match &self.content {
                ArtifactContent::Text { .. } => {}
                ArtifactContent::File { path, size, .. } => {
                    extra.insert("path".to_string(), serde_json::json!(path));
                    extra.insert("size".to_string(), serde_json::json!(size));
                }
                ArtifactContent::Resource { url, size, .. } => {
                    extra.insert("url".to_string(), serde_json::json!(url));

                    if let Some(size) = size {
                        extra.insert("size".to_string(), serde_json::json!(size));
                    }
                }
            }

            Ok(nim_chat::Document {
                id: Some(self.id.to_string()),
                title: Some(self.name.clone()),
                content,
                summary: self.summary.clone(),
                mime_type,
                created_at: Some(self.created_at),
                extra,
            })
        })
    }
}

impl Transform<nim_chat::ChatMessageContentPart> for Artifact {
    type Error = nim_error::Diagnostic;
    type Context = Context;

    fn transform<'a>(
        &'a self,
        ctx: &'a Self::Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContentPart>> + Send + 'a>> {
        Box::pin(async move {
            let (media, media_type) = match &self.content {
                ArtifactContent::Text { text } => return Ok(nim_chat::ChatMessageContentPart::Text { text: text.clone() }),
                ArtifactContent::File { path, size, media_type } => (
                    nim_chat::Media::Path {
                        path: path.clone(),
                        name: Some(self.name.clone()),
                        size: (*size).try_into().ok(),
                        mime_type: media_type.clone(),
                        summary: self.summary.clone(),
                    },
                    media_type,
                ),
                ArtifactContent::Resource {
                    url, size, media_type, ..
                } => {
                    let url: url::Url = url.parse().map_err(nim_error::Diagnostic::error)?;

                    (
                        nim_chat::Media::Url {
                            url,
                            name: Some(self.name.clone()),
                            size: size.and_then(|value| value.try_into().ok()),
                            mime_type: media_type.clone(),
                            summary: self.summary.clone(),
                        },
                        media_type,
                    )
                }
            };

            match media_type.as_deref().and_then(|value| value.split('/').next()) {
                Some("image") => Ok(nim_chat::ChatMessageContentPart::Image { media }),
                Some("audio") => Ok(nim_chat::ChatMessageContentPart::Audio { media }),
                Some("video") => Ok(nim_chat::ChatMessageContentPart::Video { media }),
                _ => Ok(nim_chat::ChatMessageContentPart::Text {
                    text: media.transform(ctx).await?,
                }),
            }
        })
    }
}

impl Transform<nim_chat::ChatMessageContentPart> for ArtifactPartial {
    type Error = nim_error::Diagnostic;
    type Context = Context;

    fn transform<'a>(
        &'a self,
        ctx: &'a Self::Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessageContentPart>> + Send + 'a>> {
        Box::pin(async move {
            let (media, media_type) = match &self.content {
                ArtifactContent::Text { text } => return Ok(nim_chat::ChatMessageContentPart::Text { text: text.clone() }),
                ArtifactContent::File { path, size, media_type } => (
                    nim_chat::Media::Path {
                        path: path.clone(),
                        name: Some(self.name.clone()),
                        size: (*size).try_into().ok(),
                        mime_type: media_type.clone(),
                        summary: self.summary.clone(),
                    },
                    media_type,
                ),
                ArtifactContent::Resource {
                    url, size, media_type, ..
                } => {
                    let url: url::Url = url.parse().map_err(nim_error::Diagnostic::error)?;

                    (
                        nim_chat::Media::Url {
                            url,
                            name: Some(self.name.clone()),
                            size: size.and_then(|value| value.try_into().ok()),
                            mime_type: media_type.clone(),
                            summary: self.summary.clone(),
                        },
                        media_type,
                    )
                }
            };

            match media_type.as_deref().and_then(|value| value.split('/').next()) {
                Some("image") => Ok(nim_chat::ChatMessageContentPart::Image { media }),
                Some("audio") => Ok(nim_chat::ChatMessageContentPart::Audio { media }),
                Some("video") => Ok(nim_chat::ChatMessageContentPart::Video { media }),
                _ => Ok(nim_chat::ChatMessageContentPart::Text {
                    text: media.transform(ctx).await?,
                }),
            }
        })
    }
}

impl Transform<String> for nim_chat::Media {
    type Error = nim_error::Diagnostic;
    type Context = Context;

    fn transform<'a>(
        &'a self,
        _ctx: &'a Self::Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<String>> + Send + 'a>> {
        Box::pin(async move {
            match self {
                nim_chat::Media::Url { name, url, summary, .. } => match summary {
                    Some(summary) => Ok(summary.clone()),
                    None => Ok(format!("[{}]({url})", name.as_deref().unwrap_or("response"))),
                },
                nim_chat::Media::Data { name, summary, .. } => {
                    Ok(summary.clone().or_else(|| name.clone()).unwrap_or_else(|| "media".into()))
                }
                nim_chat::Media::Path {
                    name,
                    path,
                    mime_type,
                    summary,
                    ..
                } => match summary {
                    Some(summary) => Ok(summary.clone()),
                    None => {
                        let name = name
                            .as_deref()
                            .or_else(|| path.file_name().and_then(|value| value.to_str()))
                            .unwrap_or("response");
                        let media_type = mime_type.as_ref().map(|value| format!(r#" "{value}""#)).unwrap_or_default();
                        Ok(format!("[{name}](file://{}{media_type})", path.display()))
                    }
                },
                _ => Err(nim_error::Diagnostic::message("unsupported media")),
            }
        })
    }
}
