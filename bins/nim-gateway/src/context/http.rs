use std::sync::Arc;
use std::time::Instant;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;

const REQUEST_ID_HEADER: &str = "X-Request-ID";

#[derive(Clone)]
pub struct HttpContext {
    request_id: uuid::Uuid,
    span: tracing::Span,
    attributes: Vec<nim::state::ContextAttribute>,
    inner: Arc<super::Context>,
}

impl HttpContext {
    pub fn request_id(&self) -> &uuid::Uuid {
        &self.request_id
    }

    pub fn span(&self) -> &tracing::Span {
        &self.span
    }

    pub fn attributes(&self) -> &[nim::state::ContextAttribute] {
        &self.attributes
    }
}

impl std::ops::Deref for HttpContext {
    type Target = super::Context;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<S> FromRequestParts<S> for HttpContext
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let ctx = parts
            .extensions
            .get::<HttpContext>()
            .cloned()
            .expect("HttpContext not found in request extensions");

        Ok(ctx)
    }
}

#[tracing::instrument(
    level = "info",
    name = "http.request",
    skip_all,
    fields(
        otel.kind = "server",
        network.protocol.name = "http",
        request_id = tracing::field::Empty,
        method = tracing::field::Empty,
        path = tracing::field::Empty,
        status = tracing::field::Empty,
        elapsed_ms = tracing::field::Empty,
    )
)]
pub async fn middleware(State(state): State<Arc<super::Context>>, mut request: Request, next: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let headers = request.headers().clone();
    let span = tracing::Span::current();
    let request_id = headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or_else(uuid::Uuid::now_v7);

    span.record("request_id", tracing::field::display(request_id));
    span.record("method", tracing::field::display(&method));
    span.record("path", tracing::field::display(&path));

    let mut attributes = Vec::new();

    if let Some(user_agent) = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if let Some(platform) = user_agent
            .split_once('(')
            .and_then(|(_, value)| value.split_once(')'))
            .map(|(value, _)| value.trim())
            .filter(|value| !value.is_empty())
        {
            attributes.push(nim::state::ContextAttribute::platform(platform));
        }

        let browser = nim::state::Browser::from_user_agent(user_agent);
        let prefixes: &[&str] = match &browser {
            nim::state::Browser::Edge => &["Edg/", "EdgA/", "EdgiOS/", "Edge/"],
            nim::state::Browser::Chrome => &["Chrome/", "CriOS/"],
            nim::state::Browser::Safari => &["Version/"],
            nim::state::Browser::Other(name) if name == "firefox" => &["Firefox/", "FxiOS/"],
            nim::state::Browser::Other(name) if name == "opera" => &["OPR/", "OPT/"],
            nim::state::Browser::Other(name) if name == "samsung" => &["SamsungBrowser/"],
            _ => &[],
        };

        let version = user_agent.split_whitespace().find_map(|part| {
            prefixes.iter().find_map(|prefix| {
                let value = part.strip_prefix(prefix)?;
                let end = value
                    .find(|character: char| !character.is_ascii_digit() && character != '.')
                    .unwrap_or(value.len());
                let version = &value[..end];

                (!version.is_empty() && version.chars().any(|character| character.is_ascii_digit())).then_some(version)
            })
        });

        attributes.push(nim::state::ContextAttribute::browser(browser, version));
    }

    if let Some(language) = headers
        .get("x-language")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        attributes.push(nim::state::ContextAttribute::language(language));
    }

    if let Some(location) = headers
        .get("x-location")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| serde_json::from_str::<nim::state::GeoLocation>(value).ok())
    {
        attributes.push(nim::state::ContextAttribute::location(location));
    }

    if let Some(timezone) = headers
        .get("x-timezone")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        attributes.push(nim::state::ContextAttribute::timezone(timezone));
    }

    request.extensions_mut().insert(HttpContext {
        request_id,
        attributes,
        inner: state,
        span: span.clone(),
    });

    let started_at = Instant::now();
    tracing::debug!("request started");

    let response = next.run(request).await;
    let elapsed_ms = started_at.elapsed().as_millis() as u64;
    let status = response.status().as_u16();

    span.record("status", status);
    span.record("elapsed_ms", elapsed_ms);

    if status >= 500 {
        tracing::error!("request completed");
    } else {
        tracing::info!("request completed");
    }

    response
}
