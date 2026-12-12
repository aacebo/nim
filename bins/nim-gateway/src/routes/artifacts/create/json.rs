use axum::response::IntoResponse;

use crate::{extract, http::HttpContext};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, serde_valid::Validate)]
pub struct Body {
    pub name: String,
    pub text: Option<String>,
    pub url: Option<String>,
    pub media_type: Option<String>,
    #[serde(default)]
    pub headers: std::collections::BTreeMap<String, String>,
}

pub async fn route(ctx: HttpContext, body: extract::Json<Body>) -> nim::error::Result<impl axum::response::IntoResponse> {
    let Body {
        name,
        text,
        url,
        media_type,
        headers,
    } = body.into_inner();

    let content = match (text, url) {
        (Some(text), None) => nim::state::ArtifactContent::Text { text },
        (None, Some(url)) => {
            let url = url::Url::parse(&url)?;
            if !matches!(url.scheme(), "http" | "https") {
                return Ok((axum::http::StatusCode::BAD_REQUEST, "resource URL must use HTTP or HTTPS").into_response());
            }
            for (name, value) in &headers {
                name.parse::<axum::http::header::HeaderName>()?;
                value.parse::<axum::http::HeaderValue>()?;
            }
            nim::state::ArtifactContent::Resource {
                url: url.to_string(),
                headers,
                size: None,
                media_type,
            }
        }
        _ => {
            return Ok((axum::http::StatusCode::BAD_REQUEST, "provide exactly one of text or url").into_response());
        }
    };

    let resource = matches!(content, nim::state::ArtifactContent::Resource { .. });
    let artifact = ctx
        .services()
        .artifacts()
        .create(nim::state::ArtifactCreate {
            name,
            content,
            context: ctx.attributes().to_vec(),
            summary: None,
            embedding: None,
            confidence: None,
            salience: None,
            strength: None,
        })
        .await?;

    let subject = if resource {
        let media_type = match &artifact.content {
            nim::state::ArtifactContent::Resource { media_type, .. } => {
                media_type.as_deref().and_then(|value| value.parse().ok())
            }
            _ => None,
        };

        media_type
            .or_else(|| {
                artifact
                    .name
                    .rsplit_once('.')
                    .and_then(|(_, extension)| mime_guess::from_ext(extension).first())
            })
            .and_then(|mime: mime::Mime| match mime.type_() {
                mime::AUDIO => Some("nim.artifact.audio.created"),
                mime::IMAGE => Some("nim.artifact.image.created"),
                mime::TEXT => Some("nim.artifact.text.created"),
                _ => None,
            })
    } else {
        Some("nim.artifact.text.created")
    };

    if let Some(subject) = subject {
        ctx.signals().publish(subject, artifact.clone()).await?;
    }

    Ok((axum::http::StatusCode::CREATED, axum::Json(artifact)).into_response())
}
