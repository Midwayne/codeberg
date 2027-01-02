use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::Json;
use axum::Router;
use codeberg_mcp::{
    compute_fingerprint, McpConfig, McpPool, McpServerConfig, McpServerStatus, McpTransportConfig,
    RmcpClient,
};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

type HeaderPair = (Option<String>, Option<String>);

#[derive(Clone, Default)]
struct MockHttpState {
    seen_headers: Arc<Mutex<Vec<HeaderPair>>>,
    deleted_sessions: Arc<Mutex<Vec<Option<String>>>>,
}

fn header_str(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|val| val.to_str().ok())
        .map(ToOwned::to_owned)
}

async fn handle_post(
    State(state): State<MockHttpState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    state.seen_headers.lock().unwrap().push((
        header_str(&headers, "authorization"),
        header_str(&headers, "x-custom-header"),
    ));

    let method = body.get("method").and_then(Value::as_str).unwrap_or("");
    let id = body.get("id").cloned().unwrap_or(Value::Null);

    match method {
        "initialize" => {
            let version = body
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-03-26");
            let payload = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": version,
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "mock-http", "version": "1.0.0" }
                }
            });
            let mut resp = (StatusCode::OK, Json(payload)).into_response();
            resp.headers_mut().insert(
                "mcp-session-id",
                HeaderValue::from_static("test-session-123"),
            );
            resp
        }
        "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
        "tools/list" => {
            let payload = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "tools": [
                        {
                            "name": "echo",
                            "description": "Echo JSON reply",
                            "inputSchema": { "type": "object" }
                        },
                        {
                            "name": "sse_echo",
                            "description": "Echo SSE reply",
                            "inputSchema": { "type": "object" }
                        }
                    ]
                }
            });
            (StatusCode::OK, Json(payload)).into_response()
        }
        "tools/call" => {
            let name = body
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let msg = body
                .pointer("/params/arguments/msg")
                .and_then(Value::as_str)
                .unwrap_or("");
            let payload = json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": format!("{name}:{msg}") }],
                    "structuredContent": { "tool": name, "msg": msg }
                }
            });

            if name == "sse_echo" {
                let sse_body = format!("event: message\ndata: {payload}\n\n");
                (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "text/event-stream")],
                    sse_body,
                )
                    .into_response()
            } else {
                (StatusCode::OK, Json(payload)).into_response()
            }
        }
        _ => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("unexpected method {method}") }
            })),
        )
            .into_response(),
    }
}

async fn handle_get() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

async fn handle_delete(State(state): State<MockHttpState>, headers: HeaderMap) -> StatusCode {
    state
        .deleted_sessions
        .lock()
        .unwrap()
        .push(header_str(&headers, "mcp-session-id"));

    StatusCode::OK
}

async fn spawn_mock_http_server() -> (String, MockHttpState) {
    let state = MockHttpState::default();
    let app = Router::new()
        .route("/mcp", post(handle_post))
        .route("/mcp", get(handle_get))
        .route("/mcp", delete(handle_delete))
        .with_state(state.clone());

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    (format!("http://{addr}/mcp"), state)
}

#[tokio::test]
async fn streamable_http_sends_custom_headers_and_handles_json_and_sse_replies() {
    let (url, state) = spawn_mock_http_server().await;
    let mut headers = BTreeMap::new();
    headers.insert("Authorization".to_string(), "Bearer test-token".to_string());
    headers.insert("X-Custom-Header".to_string(), "custom-val".to_string());

    let server = McpServerConfig {
        name: "remote".to_string(),
        transport: McpTransportConfig::StreamableHttp { url, headers },
        disabled: false,
        timeout_ms: Some(5_000),
    };
    let servers = vec![server.clone()];
    let cfg = McpConfig {
        enabled: true,
        fingerprint: compute_fingerprint(true, &servers, &[]),
        servers,
        disabled_servers: Vec::new(),
        files: Vec::new(),
        sources: BTreeMap::new(),
        warnings: Vec::new(),
    };

    let pool = McpPool::new();
    let reports = pool.sync_project("proj-http", &cfg).await;
    assert_eq!(reports.len(), 1);
    assert!(matches!(
        reports[0].status,
        McpServerStatus::Connected { tool_count: 2 }
    ));

    let tools = pool.list_all_tools("proj-http").await;
    let names: Vec<&str> = tools.iter().map(|t| t.namespaced_name.as_str()).collect();
    assert_eq!(names, vec!["mcp_remote_echo", "mcp_remote_sse_echo"]);

    let json_res = pool
        .call_tool(
            "proj-http",
            "mcp_remote_echo",
            json!({ "msg": "hello" }),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(json_res.text_content(), "echo:hello");
    assert_eq!(json_res.structured_content.unwrap()["tool"], "echo");

    let sse_res = pool
        .call_tool(
            "proj-http",
            "mcp_remote_sse_echo",
            json!({ "msg": "stream" }),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(sse_res.text_content(), "sse_echo:stream");

    let seen = state.seen_headers.lock().unwrap().clone();
    assert!(seen.len() >= 4);
    assert!(seen.iter().all(|(auth, custom)| {
        auth.as_deref() == Some("Bearer test-token") && custom.as_deref() == Some("custom-val")
    }));

    pool.shutdown_all().await;

    // Invalid header names must fail cleanly with invalid_mcp_configuration.
    let mut bad_headers = BTreeMap::new();
    bad_headers.insert("bad header name".to_string(), "value".to_string());
    let bad_server = McpServerConfig {
        name: "bad".to_string(),
        transport: McpTransportConfig::StreamableHttp {
            url: "http://127.0.0.1:9/mcp".to_string(),
            headers: bad_headers,
        },
        disabled: false,
        timeout_ms: Some(1_000),
    };
    let err = match RmcpClient::connect(&bad_server).await {
        Ok(_) => panic!("invalid header should fail"),
        Err(err) => err,
    };
    assert_eq!(err.code(), "invalid_mcp_configuration");
}

#[tokio::test]
async fn streamable_http_hung_tool_and_cancel_notification_bound_timeout() {
    use std::time::Duration;

    async fn handle_hung_post(Json(body): Json<Value>) -> Response {
        let method = body.get("method").and_then(Value::as_str).unwrap_or("");
        let id = body.get("id").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                let version = body
                    .pointer("/params/protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("2025-03-26");
                (
                    StatusCode::OK,
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": version,
                            "capabilities": { "tools": {} },
                            "serverInfo": { "name": "hung-http", "version": "1.0.0" }
                        }
                    })),
                )
                    .into_response()
            }
            "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
            // Stall both tools/call and notifications/cancelled to exercise bounded cancel timeout.
            _ => {
                tokio::time::sleep(Duration::from_secs(30)).await;
                StatusCode::ACCEPTED.into_response()
            }
        }
    }

    let app = Router::new()
        .route("/mcp", post(handle_hung_post))
        .route("/mcp", get(handle_get));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let server = McpServerConfig {
        name: "hung-http".to_string(),
        transport: McpTransportConfig::StreamableHttp {
            url: format!("http://{addr}/mcp"),
            headers: BTreeMap::new(),
        },
        disabled: false,
        timeout_ms: Some(150),
    };

    let client = RmcpClient::connect(&server).await.unwrap();
    let res = tokio::time::timeout(
        Duration::from_secs(5),
        codeberg_mcp::McpConnection::call_tool(
            &client,
            "hang",
            json!({}),
            CancellationToken::new(),
        ),
    )
    .await
    .expect("hung call_tool and cancel notification must stay bounded");

    assert_eq!(res.unwrap_err().code(), "mcp_timeout");
    let _ = codeberg_mcp::McpConnection::close(&client).await;
}
