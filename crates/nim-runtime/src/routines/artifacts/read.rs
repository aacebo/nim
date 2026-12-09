use crate::ArtifactRoutines;

impl ArtifactRoutines {
    #[tracing::instrument(skip(self))]
    pub async fn read(&self, artifact_id: nim_state::ArtifactId) -> nim_error::Result<nim_ai::MediaContent> {
        let artifact = self.context.services().artifacts().find_by_id(artifact_id).await?;
        let (content_type, content) = match &artifact.content {
            nim_state::ArtifactContent::Text { text } => (nim_ai::MediaType::Text, text.as_bytes().to_vec()),
            nim_state::ArtifactContent::File {
                path,
                size: _,
                media_type,
            } => {
                let content = tokio::fs::read(path).await?.to_vec();
                let mime_type: mime::Mime = if let Some(media_type) = media_type {
                    media_type.parse()?
                } else {
                    mime_guess::from_path(path).first_or_text_plain()
                };

                let content_type = match mime_type.type_() {
                    mime::TEXT => nim_ai::MediaType::Text,
                    #[cfg(feature = "audio")]
                    mime::AUDIO => nim_ai::MediaType::Audio,
                    #[cfg(feature = "vision")]
                    mime::IMAGE => nim_ai::MediaType::Image,
                    other => {
                        return Err(nim_error::Diagnostic::message(format!(
                            "unsupported artifact content type `{other}`"
                        )));
                    }
                };

                (content_type, content)
            }
            nim_state::ArtifactContent::Resource {
                url,
                headers,
                media_type,
                ..
            } => {
                let mut request = reqwest::Client::new().get(url);

                for (name, value) in headers {
                    request = request.header(name, value);
                }

                let content = request.send().await?.error_for_status()?.bytes().await?.to_vec();
                let mime_type: mime::Mime = if let Some(media_type) = media_type {
                    media_type.parse()?
                } else {
                    let url: url::Url = url.parse()?;
                    mime_guess::from_path(url.path()).first_or_text_plain()
                };

                let content_type = match mime_type.type_() {
                    mime::TEXT => nim_ai::MediaType::Text,
                    #[cfg(feature = "audio")]
                    mime::AUDIO => nim_ai::MediaType::Audio,
                    #[cfg(feature = "vision")]
                    mime::IMAGE => nim_ai::MediaType::Image,
                    other => {
                        return Err(nim_error::Diagnostic::message(format!(
                            "unsupported artifact content type `{other}`"
                        )));
                    }
                };

                (content_type, content)
            }
        };

        Ok(nim_ai::MediaContent::new(content_type, content))
    }
}
