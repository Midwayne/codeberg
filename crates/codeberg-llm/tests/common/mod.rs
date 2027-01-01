#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;
use futures::stream;
use serde_json::Value;
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
pub struct CapturedRequest {
    pub path_and_query: String,
    pub headers: HashMap<String, String>,
    pub raw_headers: Vec<(String, String)>,
    pub body: Value,
}

#[derive(Clone)]
pub struct MockReply {
    pub status: StatusCode,
    pub headers: Vec<(String, String)>,
    pub chunks: Vec<String>,
    pub stall_after_chunks: bool,
}

impl MockReply {
    pub fn sse(chunks: Vec<String>) -> Self {
        Self {
            status: StatusCode::OK,
            headers: vec![("content-type".to_owned(), "text/event-stream".to_owned())],
            chunks,
            stall_after_chunks: false,
        }
    }

    pub fn json_error(
        status: StatusCode,
        body: String,
        extra_headers: Vec<(String, String)>,
    ) -> Self {
        let mut headers = vec![("content-type".to_owned(), "application/json".to_owned())];
        headers.extend(extra_headers);
        Self {
            status,
            headers,
            chunks: vec![body],
            stall_after_chunks: false,
        }
    }
}

#[derive(Clone)]
struct ServerState {
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
    replies: Arc<Mutex<Vec<MockReply>>>,
}

pub async fn spawn_mock_server(
    replies: Vec<MockReply>,
) -> (String, Arc<Mutex<Vec<CapturedRequest>>>) {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let state = ServerState {
        captured: captured.clone(),
        replies: Arc::new(Mutex::new(replies.into_iter().rev().collect())),
    };

    let app = Router::new()
        .route("/{*path}", post(handle_post))
        .with_state(state);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    (format!("http://{addr}"), captured)
}

async fn handle_post(
    State(state): State<ServerState>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let raw_headers: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(k, v)| Some((k.as_str().to_ascii_lowercase(), v.to_str().ok()?.to_owned())))
        .collect();
    let header_map: HashMap<String, String> = raw_headers.iter().cloned().collect();

    let parsed_body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    state.captured.lock().unwrap().push(CapturedRequest {
        path_and_query: uri
            .path_and_query()
            .map(|pq| pq.as_str().to_owned())
            .unwrap_or_default(),
        headers: header_map,
        raw_headers,
        body: parsed_body,
    });

    let reply = state
        .replies
        .lock()
        .unwrap()
        .pop()
        .expect("unexpected extra request to mock server");

    let mut builder = Response::builder().status(reply.status);
    for (k, v) in reply.headers {
        builder = builder.header(k, v);
    }

    if reply.stall_after_chunks {
        let initial = stream::iter(
            reply
                .chunks
                .into_iter()
                .map(|c| Ok::<Bytes, std::io::Error>(Bytes::from(c))),
        );
        let hang = stream::pending::<Result<Bytes, std::io::Error>>();
        return builder
            .body(Body::from_stream(futures::StreamExt::chain(initial, hang)))
            .unwrap();
    }

    if reply.chunks.len() == 1 && reply.status != StatusCode::OK {
        return builder.body(Body::from(reply.chunks[0].clone())).unwrap();
    }

    let body_stream = stream::iter(
        reply
            .chunks
            .into_iter()
            .map(|c| Ok::<Bytes, std::io::Error>(Bytes::from(c))),
    );

    builder
        .body(Body::from_stream(body_stream))
        .unwrap()
        .into_response()
}
