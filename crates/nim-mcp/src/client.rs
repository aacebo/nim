use std::sync::{Arc, RwLock};

use rmcp::ServiceExt;

use crate::McpServerConfig;

pub struct McpClient {
    info: Arc<rmcp::model::ServerPeerInfo>,
    service: rmcp::service::RunningService<rmcp::RoleClient, ()>,
}

impl McpClient {
    pub fn info(&self) -> &rmcp::model::ServerPeerInfo {
        &self.info
    }
}

impl std::ops::Deref for McpClient {
    type Target = rmcp::service::RunningService<rmcp::RoleClient, ()>;

    fn deref(&self) -> &Self::Target {
        &self.service
    }
}

#[derive(Default)]
pub struct McpClientRegistry {
    entries: RwLock<std::collections::HashMap<String, Arc<McpClient>>>,
}

impl McpClientRegistry {
    pub fn names(&self) -> nim_error::Result<Vec<String>> {
        let entries = self.entries.read().map_err(nim_error::Diagnostic::message)?;
        Ok(entries.keys().cloned().collect())
    }

    pub fn get(&self, name: &str) -> nim_error::Result<Arc<McpClient>> {
        let entries = self.entries.read().map_err(nim_error::Diagnostic::message)?;
        entries
            .get(name)
            .cloned()
            .ok_or(nim_error::Diagnostic::message(format!("mcp client `{name}` not found")))
    }

    pub fn register(&mut self, name: &str, client: McpClient) -> nim_error::Result<()> {
        let mut entries = self.entries.write().map_err(nim_error::Diagnostic::message)?;
        entries.insert(name.to_string(), Arc::new(client));
        Ok(())
    }

    pub fn unregister(&mut self, name: &str) -> nim_error::Result<Option<Arc<McpClient>>> {
        let mut entries = self.entries.write().map_err(nim_error::Diagnostic::message)?;
        Ok(entries.remove(name))
    }
}

impl McpClientRegistry {
    pub async fn load(entries: impl IntoIterator<Item = (String, McpServerConfig)>) -> nim_error::Result<Self> {
        let mut registry = Self::default();

        for (name, config) in entries {
            let service = match config {
                McpServerConfig::Http { url, headers } => {
                    let config = rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig::with_uri(url)
                        .custom_headers(
                            headers
                                .into_iter()
                                .map(|(k, v)| Ok::<_, Box<dyn std::error::Error + Send + Sync>>((k.parse()?, v.parse()?)))
                                .collect::<Result<_, _>>()
                                .map_err(nim_error::Diagnostic::message)?,
                        );
                    ().serve(rmcp::transport::StreamableHttpClientTransport::from_config(config))
                        .await?
                }
                McpServerConfig::Stdio { command, args, env } => {
                    let mut cmd = tokio::process::Command::new(command);

                    cmd.args(args);
                    cmd.envs(env);
                    ().serve(rmcp::transport::TokioChildProcess::new(cmd)?).await?
                }
            };

            let info = service
                .peer_info()
                .ok_or(nim_error::Diagnostic::message("mcp peer info unavailable"))?;

            registry.register(&name, McpClient { info, service })?;
        }

        Ok(registry)
    }
}
