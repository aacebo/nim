mod signal;

pub use signal::*;

use crate::Config;

#[derive(Clone)]
pub struct Context {
    span: tracing::Span,
    config: Config,
    pool: std::sync::Arc<sqlx::PgPool>,
    signals: std::sync::Arc<nim::signals::Client>,
    runtime: std::sync::Arc<nim::runtime::Runtime>,
}

impl Context {
    pub fn span(&self) -> &tracing::Span {
        &self.span
    }

    pub fn services(&self) -> nim::state::Services<'_> {
        nim::state::Services::new(&self.pool)
    }

    pub fn runtime(&self) -> &nim::runtime::Runtime {
        &self.runtime
    }

    pub fn signals(&self) -> &nim::signals::Client {
        &self.signals
    }

    pub fn into_signal(self, id: uuid::Uuid, message: nim::signals::Message) -> SignalContext {
        SignalContext::new(self, id, message)
    }
}

impl Context {
    #[tracing::instrument]
    pub async fn connect(span: tracing::Span, config: Config) -> nim::error::Result<Self> {
        let pool = std::sync::Arc::new(
            sqlx::postgres::PgPoolOptions::new()
                .max_connections(5)
                .connect(&config.database_url)
                .await?,
        );

        sqlx::migrate!("../../crates/nim-store/migrations").run(pool.as_ref()).await?;
        let signals = nim::signals::connect("exec", &config.nats_url).await?;
        let signals = std::sync::Arc::new(signals);
        let runtime = std::sync::Arc::new(
            nim::runtime::Builder::new()
                .postgres(pool.clone())
                .signals(signals.clone())
                .builtin()?
                .adapter(
                    nim::runtime::CustomAdapter::new()
                        .on_tool_call(on_tool_call)
                        .on_tool_response(on_tool_response),
                )?
                .try_build()?,
        );

        Ok(Self {
            span,
            config,
            pool,
            signals,
            runtime,
        })
    }
}

impl std::ops::Deref for Context {
    type Target = Config;

    fn deref(&self) -> &Self::Target {
        &self.config
    }
}

async fn on_tool_call(ctx: nim::runtime::ChatContext, call: nim::chat::ToolCall) -> nim::error::Result<()> {
    let tasks = ctx.services().tasks();
    let existing = tasks.find_by_message_external_id(*ctx.message_id(), &call.id).await?;

    let (task, created) = match existing {
        Some(task) => (task, false),
        None => {
            let task = tasks
                .create(nim::state::TaskCreate {
                    name: format!("tool.{}", call.name),
                    parent_id: None,
                    source: nim::state::Source::System,
                })
                .await?;

            match tasks.link_message(*ctx.message_id(), task.id, Some(call.id.clone())).await {
                Ok(_) => (task, true),
                Err(error) => {
                    tasks.delete(task.id).await?;

                    match tasks.find_by_message_external_id(*ctx.message_id(), &call.id).await? {
                        Some(task) => (task, false),
                        None => return Err(error),
                    }
                }
            }
        }
    };

    if created {
        ctx.signals()
            .publish("nim.message.task.created", (ctx.message_id(), &task))
            .await?;
    }

    if !matches!(task.status, nim::state::TaskStatus::Pending) {
        return Ok(());
    }

    let task = ctx
        .services()
        .tasks()
        .update(
            task.id,
            nim::state::TaskUpdate {
                status: Some(nim::state::TaskStatus::Started {
                    output: None,
                    started_at: chrono::Utc::now(),
                }),
                ..Default::default()
            },
        )
        .await?;

    ctx.signals()
        .publish("nim.message.task.started", (ctx.message_id(), &task))
        .await?;
    Ok(())
}

async fn on_tool_response(
    ctx: nim::runtime::ChatContext,
    call: nim::chat::ToolCall,
    result: nim::error::Result<nim::chat::ChatMessageContent>,
) -> nim::error::Result<()> {
    let task = ctx
        .services()
        .tasks()
        .find_by_message_external_id(*ctx.message_id(), &call.id)
        .await?
        .ok_or_else(|| nim::error::Diagnostic::message("tool task not found"))?;

    let nim::state::TaskStatus::Started { started_at, .. } = task.status else {
        return Ok(());
    };

    let ended_at = chrono::Utc::now();
    let (subject, status) = match result {
        Ok(content) => {
            let output = match content {
                nim::chat::ChatMessageContent::String(text) => {
                    nim::state::TaskOutput::Object(nim::state::TaskContent::Text { text })
                }
                nim::chat::ChatMessageContent::Parts(parts) => nim::state::TaskOutput::Array(
                    parts
                        .into_iter()
                        .map(|part| match part {
                            nim::chat::ChatMessageContentPart::Text { text } => Ok(nim::state::TaskContent::Text { text }),
                            nim::chat::ChatMessageContentPart::Json { json } => Ok(nim::state::TaskContent::Json { json }),
                            part => Ok(nim::state::TaskContent::Json {
                                json: serde_json::to_value(part)?,
                            }),
                        })
                        .collect::<nim::error::Result<_>>()?,
                ),
                content => nim::state::TaskOutput::Object(nim::state::TaskContent::Json {
                    json: serde_json::to_value(content)?,
                }),
            };

            (
                "nim.message.task.completed",
                nim::state::TaskStatus::Complete {
                    output: Some(output),
                    started_at,
                    ended_at,
                },
            )
        }
        Err(error) => (
            "nim.message.task.failed",
            nim::state::TaskStatus::Error {
                reason: error.to_string(),
                started_at,
                ended_at,
            },
        ),
    };

    let task = ctx
        .services()
        .tasks()
        .update(
            task.id,
            nim::state::TaskUpdate {
                status: Some(status),
                ..Default::default()
            },
        )
        .await?;

    ctx.signals().publish(subject, (ctx.message_id(), &task)).await?;
    Ok(())
}
