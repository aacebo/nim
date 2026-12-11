use async_nats::jetstream;
use opentelemetry::propagation::TextMapPropagator;
use opentelemetry_sdk::propagation::TraceContextPropagator;
use tracing_opentelemetry::OpenTelemetrySpanExt;

use crate::{Signal, Stream, headers::NatsInjector};

#[derive(Clone)]
pub struct Client {
    name: String,
    context: jetstream::Context,
    propagator: TraceContextPropagator,
}

impl Client {
    pub(crate) fn new(name: impl AsRef<str>, context: jetstream::Context) -> Self {
        Self {
            name: name.as_ref().to_string(),
            context,
            propagator: TraceContextPropagator::new(),
        }
    }

    pub fn source(&self, source_id: uuid::Uuid) -> SourceClient {
        SourceClient {
            source_id,
            inner: self.clone(),
        }
    }

    #[tracing::instrument(
        name = "signal.publish",
        skip(self),
        fields(otel.kind = "producer", messaging.system = "nats"),
    )]
    pub async fn publish<S, T>(&self, subject: S, signal: T) -> nim_error::Result<()>
    where
        S: std::fmt::Debug + async_nats::ToSubject,
        T: std::fmt::Debug + serde::Serialize,
    {
        let signal = Signal {
            id: uuid::Uuid::now_v7(),
            source_id: None,
            content: signal,
            sent_at: chrono::Utc::now(),
        };

        let bytes = serde_json::to_vec(&signal)?;
        let context = tracing::Span::current().context();
        let mut headers = async_nats::HeaderMap::new();

        headers.insert("nim-source-service", format!("nim-{}", self.name));
        self.propagator
            .inject_context(&context, &mut NatsInjector::from(&mut headers));

        let _ = self
            .context
            .publish_with_headers(subject, headers, bytes.into())
            .await?
            .await?;
        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub async fn subscribe<S>(&self, subject: S) -> nim_error::Result<Stream>
    where
        S: std::fmt::Debug + async_nats::ToSubject,
    {
        let name = self.context.stream_by_subject(subject.to_subject().as_str()).await?;
        let stream = self.context.get_stream(&name).await?;
        let consumer = stream
            .get_or_create_consumer(
                &self.name,
                async_nats::jetstream::consumer::pull::Config {
                    durable_name: Some(self.name.clone()),
                    filter_subject: subject.to_subject().into_string(),
                    ack_wait: std::time::Duration::from_mins(5),
                    ..Default::default()
                },
            )
            .await?;

        let stream = consumer.messages().await?;
        Ok(Stream::new(stream, self.propagator.clone()))
    }

    #[tracing::instrument(skip(self))]
    pub async fn subscribe_many(&self, subjects: &[&str]) -> nim_error::Result<Stream> {
        let first = subjects
            .first()
            .ok_or_else(|| nim_error::Diagnostic::message("at least one signal subject is required"))?;
        let name = self.context.stream_by_subject(*first).await?;

        for subject in &subjects[1..] {
            if self.context.stream_by_subject(*subject).await? != name {
                return Err(nim_error::Diagnostic::message(
                    "signal subjects must belong to the same stream",
                ));
            }
        }

        let stream = self.context.get_stream(&name).await?;
        let consumer = stream
            .create_consumer(async_nats::jetstream::consumer::pull::Config {
                durable_name: Some(self.name.clone()),
                filter_subjects: subjects.iter().map(|subject| (*subject).to_string()).collect(),
                ack_wait: std::time::Duration::from_mins(5),
                ..Default::default()
            })
            .await?;

        let stream = consumer.messages().await?;
        Ok(Stream::new(stream, self.propagator.clone()))
    }
}

pub struct SourceClient {
    source_id: uuid::Uuid,
    inner: Client,
}

impl SourceClient {
    #[tracing::instrument(
        name = "signal.publish",
        skip(self),
        fields(otel.kind = "producer", messaging.system = "nats"),
    )]
    pub async fn publish<S, T>(&self, subject: S, signal: T) -> nim_error::Result<()>
    where
        S: std::fmt::Debug + async_nats::ToSubject,
        T: std::fmt::Debug + serde::Serialize,
    {
        let context = tracing::Span::current().context();
        let signal = Signal {
            id: uuid::Uuid::now_v7(),
            source_id: Some(self.source_id),
            content: signal,
            sent_at: chrono::Utc::now(),
        };

        let bytes = serde_json::to_vec(&signal)?;
        let mut headers = async_nats::HeaderMap::new();

        headers.insert("nim-source-service", format!("nim-{}", self.inner.name));
        self.inner
            .propagator
            .inject_context(&context, &mut NatsInjector::from(&mut headers));

        let _ = self
            .inner
            .context
            .publish_with_headers(subject, headers, bytes.into())
            .await?
            .await?;
        Ok(())
    }
}
