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
                .mcp(vec![(
                    "filesystem".into(),
                    nim::mcp::McpServerConfig::Stdio {
                        command: "npx".into(),
                        args: vec![
                            "-y".into(),
                            "@modelcontextprotocol/server-filesystem@latest".into(),
                            format!("~/Desktop"),
                            format!("~/Downloads"),
                            format!("~/Documents"),
                        ],
                        env: Default::default(),
                    },
                )])
                .await?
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
    let response = ctx.services().messages().find_by_id(*ctx.message_id()).await?;
    let event = ctx
        .services()
        .tasks()
        .create_event(
            *ctx.task_id(),
            "nim.message.response.tool.started",
            nim::state::TaskContent::Json {
                json: serde_json::json!({
                    "chat_id": response.chat_id,
                    "request_id": response.reply_to_id,
                    "response_id": response.id,
                    "call": call,
                }),
            },
        )
        .await?;

    ctx.signals().publish(event.name.clone(), &event).await?;
    Ok(())
}

async fn on_tool_response(
    ctx: nim::runtime::ChatContext,
    call: nim::chat::ToolCall,
    result: nim::error::Result<nim::chat::ChatMessageContent>,
) -> nim::error::Result<()> {
    let response = ctx.services().messages().find_by_id(*ctx.message_id()).await?;
    let (name, output, reason) = match result {
        Ok(output) => ("nim.message.response.tool.completed", Some(output), None),
        Err(error) => ("nim.message.response.tool.failed", None, Some(error.to_string())),
    };

    let event = ctx
        .services()
        .tasks()
        .create_event(
            *ctx.task_id(),
            name,
            nim::state::TaskContent::Json {
                json: serde_json::json!({
                    "chat_id": response.chat_id,
                    "request_id": response.reply_to_id,
                    "response_id": response.id,
                    "call": call,
                    "output": output,
                    "reason": reason,
                }),
            },
        )
        .await?;

    ctx.signals().publish(event.name.clone(), &event).await?;
    Ok(())
}
