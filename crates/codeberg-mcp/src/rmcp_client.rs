//! Official `rmcp` 3.17 client implementation for stdio and Streamable HTTP MCP servers.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use rmcp::model::{CallToolRequest, ClientConfig, ClientRequest, ServerResult};
use rmcp::service::{Peer, PeerRequestOptions, RoleClient, RunningService};
use serde_json::Value;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use crate::connection::{McpConnection, McpConnector};
use crate::error::McpError;
use crate::rmcp_transport::{
    build_call_params, connect_http_service, initialize_service, map_service_error,
    spawn_stdio_transport, unsupported_sse_error,
};
use crate::types::{McpCallResult, McpServerConfig, McpToolDescriptor, McpTransportConfig};

/// Active MCP connection backed by `rmcp::service::RunningService`.
pub struct RmcpClient {
    server_name: String,
    timeout: Duration,
    service: Mutex<Option<RunningService<RoleClient, ClientConfig>>>,
}

impl RmcpClient {
    /// Connects to an MCP server using the official `rmcp` transport for its config.
    pub async fn connect(server: &McpServerConfig) -> Result<Self, McpError> {
        let timeout = server.timeout();

        let service = match &server.transport {
            McpTransportConfig::Stdio {
                command,
                args,
                env,
                cwd,
            } => {
                let transport =
                    spawn_stdio_transport(&server.name, command, args, env, cwd.as_deref())?;
                initialize_service(&server.name, transport, timeout).await?
            }
            McpTransportConfig::StreamableHttp { url, headers } => {
                connect_http_service(&server.name, url, headers, timeout).await?
            }
            McpTransportConfig::Sse { .. } => return Err(unsupported_sse_error(&server.name)),
        };

        Ok(Self {
            server_name: server.name.clone(),
            timeout,
            service: Mutex::new(Some(service)),
        })
    }

    async fn peer(&self) -> Result<Peer<RoleClient>, McpError> {
        let guard = self.service.lock().await;
        let running = guard.as_ref().ok_or_else(|| {
            McpError::Transport(format!("server '{}' is closed", self.server_name))
        })?;

        Ok(running.peer().clone())
    }
}

#[async_trait]
impl McpConnection for RmcpClient {
    async fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, McpError> {
        let peer = self.peer().await?;
        let tools = tokio::time::timeout(self.timeout, peer.list_all_tools())
            .await
            .map_err(|_| McpError::Timeout)?
            .map_err(|err| map_service_error(&self.server_name, err))?;

        Ok(tools
            .iter()
            .map(|tool| McpToolDescriptor::from_rmcp(&self.server_name, tool))
            .collect())
    }

    async fn call_tool(
        &self,
        tool: &str,
        args: Value,
        cancel: CancellationToken,
    ) -> Result<McpCallResult, McpError> {
        if cancel.is_cancelled() {
            return Err(McpError::Cancelled);
        }

        let params = build_call_params(tool, args)?;
        let peer = self.peer().await?;
        let request = ClientRequest::CallToolRequest(CallToolRequest::new(params));
        let deadline = tokio::time::Instant::now() + self.timeout;
        let cancel_timeout = Duration::from_secs(2);

        let send_fut = peer.send_cancellable_request(request, PeerRequestOptions::default());
        let mut handle = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(McpError::Cancelled),
            _ = tokio::time::sleep_until(deadline) => return Err(McpError::Timeout),
            res = send_fut => res.map_err(|err| map_service_error(&self.server_name, err))?,
        };

        let response = tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                let _ = tokio::time::timeout(
                    cancel_timeout,
                    handle.cancel(Some("cancelled by caller".to_string())),
                )
                .await;
                return Err(McpError::Cancelled);
            }
            _ = tokio::time::sleep_until(deadline) => {
                let _ = tokio::time::timeout(
                    cancel_timeout,
                    handle.cancel(Some("tool call timed out".to_string())),
                )
                .await;
                return Err(McpError::Timeout);
            }
            res = &mut handle.rx => {
                res.map_err(|_| {
                    McpError::Transport(format!(
                        "server '{}' dropped response channel",
                        self.server_name
                    ))
                })?
                .map_err(|err| map_service_error(&self.server_name, err))?
            }
        };

        match response {
            ServerResult::CallToolResult(result) => Ok(McpCallResult::from_rmcp(result)),
            other => Err(McpError::Protocol(format!(
                "server '{}' returned unexpected result for tool '{tool}': {other:?}",
                self.server_name
            ))),
        }
    }

    async fn close(&self) -> Result<(), McpError> {
        let taken = self.service.lock().await.take();

        if let Some(service) = taken {
            service.cancel().await.map_err(|err| {
                McpError::Transport(format!("failed closing '{}': {err}", self.server_name))
            })?;
        }

        Ok(())
    }
}

/// Default [`McpConnector`] opening real [`RmcpClient`] sessions.
#[derive(Debug, Default, Clone, Copy)]
pub struct RmcpConnector;

#[async_trait]
impl McpConnector for RmcpConnector {
    async fn connect(&self, server: &McpServerConfig) -> Result<Arc<dyn McpConnection>, McpError> {
        let client = RmcpClient::connect(server).await?;

        Ok(Arc::new(client))
    }
}
