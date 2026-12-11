use nim_state::{ArtifactContent, ArtifactId, Message};

use crate::{Context, Transform};

impl Transform<nim_chat::ChatMessage> for Message {
    type Error = nim_error::Diagnostic;
    type Context = Context;

    fn transform<'a>(
        &'a self,
        ctx: &'a Self::Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<nim_chat::ChatMessage>> + Send + 'a>> {
        Box::pin(async move {
            let mut message = self.content.clone();
            let content = match &mut message {
                nim_chat::ChatMessage::System(value) => Some(&mut value.content),
                nim_chat::ChatMessage::User(value) => Some(&mut value.content),
                nim_chat::ChatMessage::Agent(value) => value.content.as_mut(),
                nim_chat::ChatMessage::Tool(value) => value.content.as_mut(),
                _ => None,
            };

            if let Some(nim_chat::ChatMessageContent::Parts(parts)) = content {
                let mut output = Vec::with_capacity(parts.len());
                let mut errors = Vec::new();

                for part in parts.iter() {
                    let nim_chat::ChatMessageContentPart::Artifact { id, .. } = part else {
                        output.push(part.clone());
                        continue;
                    };

                    let id: ArtifactId = id.parse()?;
                    let artifact = ctx.services().artifacts().find_by_id(id).await?;

                    match artifact.transform(ctx).await {
                        Err(err) => errors.push(err),
                        Ok(v) => output.push(v),
                    }
                }

                if !errors.is_empty() {
                    return Err(nim_error::Diagnostic::new().append(errors));
                }

                *parts = output;
            }

            Ok(message)
        })
    }
}

impl Transform<String> for Message {
    type Error = nim_error::Diagnostic;
    type Context = Context;

    fn transform<'a>(
        &'a self,
        ctx: &'a Self::Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<String>> + Send + 'a>> {
        Box::pin(async move {
            match self.content.content() {
                Some(nim_chat::ChatMessageContent::String(text)) => Ok(text.clone()),
                Some(nim_chat::ChatMessageContent::Parts(parts)) => {
                    let mut output = Vec::with_capacity(parts.len());

                    for part in parts {
                        if matches!(part, nim_chat::ChatMessageContentPart::Thinking { .. }) {
                            continue;
                        }

                        output.push(match part {
                            nim_chat::ChatMessageContentPart::Text { text } => text.clone(),
                            nim_chat::ChatMessageContentPart::Json { json } => json.to_string(),
                            nim_chat::ChatMessageContentPart::Url { url } => url.to_string(),
                            nim_chat::ChatMessageContentPart::Speak { speak } => speak.clone(),
                            nim_chat::ChatMessageContentPart::Widget(widget) => serde_json::to_string(widget)?,
                            nim_chat::ChatMessageContentPart::Image { media }
                            | nim_chat::ChatMessageContentPart::Audio { media }
                            | nim_chat::ChatMessageContentPart::Video { media } => media.transform(ctx).await?,
                            nim_chat::ChatMessageContentPart::Artifact { id, .. } => {
                                let id: ArtifactId = id.parse()?;
                                let artifact = ctx.services().artifacts().find_by_id(id).await?;

                                match artifact.summary {
                                    Some(summary) => summary,
                                    None => match artifact.content {
                                        ArtifactContent::Text { text } => text,
                                        ArtifactContent::Resource { url, .. } => format!("[{}]({})", artifact.name, url),
                                        ArtifactContent::File { path, media_type, .. } => {
                                            let media_type =
                                                media_type.as_ref().map(|value| format!(r#" "{value}""#)).unwrap_or_default();
                                            format!("[{}](file://{}{})", artifact.name, path.display(), media_type)
                                        }
                                    },
                                }
                            }
                            _ => return Err(nim_error::Diagnostic::message("unsupported message content part")),
                        });
                    }

                    Ok(output.join(""))
                }
                None => Ok(String::new()),
                _ => Err(nim_error::Diagnostic::message("unsupported message content")),
            }
        })
    }
}
