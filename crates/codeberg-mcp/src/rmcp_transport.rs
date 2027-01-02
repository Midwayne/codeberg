//! Transport builders, initialize helper, and error mapping for `RmcpClient`.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use http::{HeaderName, HeaderValue};
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::{
    serve_client_with_lifecycle_and_ct, ClientInitializeError, ClientLifecycleMode, RoleClient,
    RunningService, ServiceError,
};
use rmcp::transport::child_process::process_wrap::tokio::CommandWrap;
use rmcp::transport::child_process::TokioChildProcess;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::StreamableHttpClientTransport;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use crate::error::McpError;

#[cfg(not(windows))]
const MINIMAL_ENV_KEYS: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "TERM",
    "TZ",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

#[cfg(windows)]
const MINIMAL_ENV_KEYS: &[&str] = &[
    "PATH",
    "SYSTEMROOT",
    "WINDIR",
    "COMSPEC",
    "PATHEXT",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
];

pub(crate) fn spawn_stdio_transport(
    server_name: &str,
    command: &str,
    args: &[String],
    env: &BTreeMap<String, String>,
    cwd: Option<&Path>,
) -> Result<TokioChildProcess, McpError> {
    let cmd = CommandWrap::with_new(command, |inner| {
        inner.args(args);
        // Isolate stdio servers from ambient secrets while keeping basic runtime paths.
        inner.env_clear();

        for key in MINIMAL_ENV_KEYS {
            if let Some(value) = std::env::var_os(key) {
                inner.env(key, value);
            }
        }

        inner.envs(env);

        if let Some(dir) = cwd {
            inner.current_dir(dir);
        }
    });

    let (transport, _stderr) = TokioChildProcess::builder(cmd)
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| {
            McpError::Transport(format!(
                "failed to spawn MCP server '{server_name}' ({command}): {err}"
            ))
        })?;

    Ok(transport)
}

pub(crate) async fn connect_http_service(
    server_name: &str,
    url: &str,
    headers: &BTreeMap<String, String>,
    timeout: Duration,
) -> Result<RunningService<RoleClient, ClientConfig>, McpError> {
    let header_map = build_header_map(server_name, headers)?;
    let config =
        StreamableHttpClientTransportConfig::with_uri(url.to_string()).custom_headers(header_map);
    let transport = StreamableHttpClientTransport::from_config(config);

    initialize_service(server_name, transport, timeout).await
}

pub(crate) async fn initialize_service<T, E, A>(
    server_name: &str,
    transport: T,
    timeout: Duration,
) -> Result<RunningService<RoleClient, ClientConfig>, McpError>
where
    T: rmcp::transport::IntoTransport<RoleClient, E, A>,
    E: std::error::Error + Send + Sync + 'static,
{
    let ct = CancellationToken::new();
    let config = ClientConfig::new(
        ClientCapabilities::default(),
        Implementation::new("codeberg", env!("CARGO_PKG_VERSION")),
    );

    // Use Initialize directly to avoid racy server/discover fallback on slow-starting servers.
    let init = serve_client_with_lifecycle_and_ct(
        config,
        transport,
        ClientLifecycleMode::Initialize,
        ct.clone(),
    );

    match tokio::time::timeout(timeout, init).await {
        Ok(Ok(service)) => Ok(service),
        Ok(Err(err)) => Err(map_init_error(server_name, err)),
        Err(_) => {
            ct.cancel();
            Err(McpError::Timeout)
        }
    }
}

pub(crate) fn build_call_params(
    tool: &str,
    args: Value,
) -> Result<CallToolRequestParams, McpError> {
    let params = CallToolRequestParams::new(tool.to_string());

    match args {
        Value::Null => Ok(params),
        Value::Object(map) => Ok(params.with_arguments(map)),
        _ => Err(McpError::Configuration(format!(
            "tool '{tool}' arguments must be a JSON object or null"
        ))),
    }
}

pub(crate) fn unsupported_sse_error(server_name: &str) -> McpError {
    McpError::UnsupportedTransport {
        server: server_name.to_string(),
        kind: "sse".to_string(),
        message: "legacy 2024-11-05 HTTP+SSE transport is not supported by rmcp 3.17; update mcp.json to point at the server's Streamable HTTP endpoint (for example, /mcp) and remove \"type\": \"sse\"".to_string(),
    }
}

pub(crate) fn map_service_error(server_name: &str, err: ServiceError) -> McpError {
    match err {
        ServiceError::Cancelled { .. } => McpError::Cancelled,
        ServiceError::Timeout { .. } => McpError::Timeout,
        ServiceError::McpError(data) => {
            McpError::Protocol(format!("server '{server_name}' returned error: {data}"))
        }
        other => McpError::Transport(format!("server '{server_name}' request failed: {other}")),
    }
}

fn build_header_map(
    server_name: &str,
    headers: &BTreeMap<String, String>,
) -> Result<HashMap<HeaderName, HeaderValue>, McpError> {
    let mut map = HashMap::with_capacity(headers.len());

    for (raw_name, raw_value) in headers {
        let name = HeaderName::from_bytes(raw_name.as_bytes()).map_err(|err| {
            McpError::Configuration(format!(
                "server '{server_name}': invalid HTTP header name '{raw_name}': {err}"
            ))
        })?;
        let value = HeaderValue::from_str(raw_value).map_err(|err| {
            McpError::Configuration(format!(
                "server '{server_name}': invalid HTTP header value for '{raw_name}': {err}"
            ))
        })?;

        map.insert(name, value);
    }

    Ok(map)
}

fn map_init_error(server_name: &str, err: ClientInitializeError) -> McpError {
    match err {
        ClientInitializeError::Cancelled => McpError::Cancelled,
        ClientInitializeError::JsonRpcError(data) => McpError::Protocol(format!(
            "server '{server_name}' rejected initialize: {data}"
        )),
        other => McpError::Transport(format!("server '{server_name}' initialize failed: {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_service_error_maps_timeout_variant() {
        let err = map_service_error(
            "srv",
            ServiceError::Timeout {
                timeout: Duration::from_secs(5),
            },
        );
        assert!(matches!(err, McpError::Timeout));
        assert_eq!(err.code(), "mcp_timeout");
    }
}
