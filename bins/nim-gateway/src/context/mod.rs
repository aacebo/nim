use crate::{Config, Sockets};

pub mod http;

#[derive(Clone)]
pub struct Context {
    config: Config,
    sockets: Sockets,
    pool: std::sync::Arc<sqlx::PgPool>,
    signals: std::sync::Arc<nim::signals::Client>,
    runtime: std::sync::Arc<nim::runtime::Runtime>,
}

impl Context {
    pub fn services(&self) -> nim::state::Services<'_> {
        nim::state::Services::new(&self.pool)
    }

    pub fn signals(&self) -> &nim::signals::Client {
        &self.signals
    }

    pub fn runtime(&self) -> &nim::runtime::Runtime {
        &self.runtime
    }

    pub fn sockets(&self) -> &Sockets {
        &self.sockets
    }
}

impl Context {
    #[tracing::instrument]
    pub async fn connect(config: Config) -> nim::error::Result<Self> {
        let pool = std::sync::Arc::new(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(5)
                .connect(&config.database_url)
                .await?,
        );

        sqlx::migrate!("../../crates/nim-store/migrations").run(pool.as_ref()).await?;
        let signals = nim::signals::connect_with(
            "gateway",
            &config.nats_url,
            nim::signals::ConnectOptions {
                streams: vec![
                    nim::signals::StreamConfig {
                        name: "ARTIFACTS".into(),
                        max_messages: 10_000,
                        subjects: vec![
                            // Persistence
                            "nim.artifact.image.created".into(),
                            "nim.artifact.audio.created".into(),
                            "nim.artifact.text.created".into(),
                            "nim.artifact.unknown.created".into(),
                            // Interpretation
                            "nim.artifact.interpretation.started".into(),
                            "nim.artifact.interpretation.completed".into(),
                            "nim.artifact.interpretation.failed".into(),
                            // Evaluation
                            "nim.artifact.evaluation.started".into(),
                            "nim.artifact.evaluation.completed".into(),
                            "nim.artifact.evaluation.failed".into(),
                        ],
                        ..Default::default()
                    },
                    nim::signals::StreamConfig {
                        name: "MEMORIES".into(),
                        max_messages: 10_000,
                        subjects: vec![
                            // Persistence
                            "nim.memory.created".into(),
                            "nim.memory.updated".into(),
                            "nim.memory.deleted".into(),
                            // Encoding
                            "nim.memory.encoding.started".into(),
                            "nim.memory.encoding.completed".into(),
                            "nim.memory.encoding.failed".into(),
                            // Recall
                            "nim.memory.recall.started".into(),
                            "nim.memory.recall.completed".into(),
                            "nim.memory.recall.failed".into(),
                            // Classification
                            "nim.memory.classification.started".into(),
                            "nim.memory.classification.completed".into(),
                            "nim.memory.classification.failed".into(),
                            // Evaluation
                            "nim.memory.evaluation.started".into(),
                            "nim.memory.evaluation.completed".into(),
                            "nim.memory.evaluation.failed".into(),
                            // Consolidation
                            "nim.memory.consolidation.started".into(),
                            "nim.memory.consolidation.completed".into(),
                            "nim.memory.consolidation.failed".into(),
                        ],
                        ..Default::default()
                    },
                    nim::signals::StreamConfig {
                        name: "ENTITIES".into(),
                        max_messages: 10_000,
                        subjects: vec![
                            // Persistence
                            "nim.entity.created".into(),
                            "nim.entity.updated".into(),
                            "nim.entity.deleted".into(),
                            // Extraction
                            "nim.entity.extraction.started".into(),
                            "nim.entity.extraction.completed".into(),
                            "nim.entity.extraction.failed".into(),
                            // Resolution
                            "nim.entity.resolution.started".into(),
                            "nim.entity.resolution.completed".into(),
                            "nim.entity.resolution.failed".into(),
                            // Classification
                            "nim.entity.classification.started".into(),
                            "nim.entity.classification.completed".into(),
                            "nim.entity.classification.failed".into(),
                            // Linking
                            "nim.entity.linking.started".into(),
                            "nim.entity.linking.completed".into(),
                            "nim.entity.linking.failed".into(),
                            // Consolidation
                            "nim.entity.consolidation.started".into(),
                            "nim.entity.consolidation.completed".into(),
                            "nim.entity.consolidation.failed".into(),
                        ],
                        ..Default::default()
                    },
                    nim::signals::StreamConfig {
                        name: "CHATS".into(),
                        max_messages: 10_000,
                        subjects: vec![
                            // Persistence
                            "nim.chat.created".into(),
                            "nim.chat.updated".into(),
                            "nim.chat.deleted".into(),
                            // Evaluation
                            "nim.chat.evaluation.started".into(),
                            "nim.chat.evaluation.completed".into(),
                            "nim.chat.evaluation.failed".into(),
                            // Summarization
                            "nim.chat.summarization.started".into(),
                            "nim.chat.summarization.completed".into(),
                            "nim.chat.summarization.failed".into(),
                        ],
                        ..Default::default()
                    },
                    nim::signals::StreamConfig {
                        name: "MESSAGES".into(),
                        max_messages: 10_000,
                        subjects: vec![
                            // Persistence
                            "nim.message.created".into(),
                            "nim.message.updated".into(),
                            "nim.message.deleted".into(),
                            // Interpretation
                            "nim.message.interpretation.started".into(),
                            "nim.message.interpretation.completed".into(),
                            "nim.message.interpretation.failed".into(),
                            // Evaluation
                            "nim.message.evaluation.started".into(),
                            "nim.message.evaluation.completed".into(),
                            "nim.message.evaluation.failed".into(),
                            // Response
                            "nim.message.response.started".into(),
                            "nim.message.response.retry".into(),
                            "nim.message.response.delta".into(),
                            "nim.message.response.completed".into(),
                            "nim.message.response.failed".into(),
                            "nim.message.response.cancelled".into(),
                            "nim.message.response.tool.started".into(),
                            "nim.message.response.tool.completed".into(),
                            "nim.message.response.tool.failed".into(),
                            // Tasks
                            "nim.message.task.created".into(),
                            "nim.message.task.started".into(),
                            "nim.message.task.completed".into(),
                            "nim.message.task.failed".into(),
                        ],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        )
        .await?;

        let signals = std::sync::Arc::new(signals);
        let runtime = std::sync::Arc::new(
            nim::runtime::Builder::new()
                .postgres(pool.clone())
                .signals(signals.clone())
                .try_build()?,
        );

        Ok(Self {
            config,
            pool,
            signals,
            runtime,
            sockets: Sockets::default(),
        })
    }
}

impl std::ops::Deref for Context {
    type Target = Config;

    fn deref(&self) -> &Self::Target {
        &self.config
    }
}
