mod catalog;
mod graph;
mod imports;
mod index;
mod pipeline;
mod projects;
mod resources;
mod workspace;

use axum::{
    body::{to_bytes, Body},
    http::Request,
    Router,
};
use serde_json::{json, Value};
use tower::ServiceExt;

async fn request(app: &Router, path: &str, body: Value, status: u16) -> Value {
    send(
        app,
        if body.is_null() { "GET" } else { "POST" },
        path,
        body,
        status,
    )
    .await
}

async fn send(app: &Router, method: &str, path: &str, body: Value, status: u16) -> Value {
    let req = Request::builder()
        .uri(path)
        .method(method)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let code = res.status();
    let data = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(code, status, "{data:?}");
    serde_json::from_slice(&data).unwrap()
}

async fn call(app: &Router, name: &str, args: Value) -> Value {
    request(app, "/tools/call", json!({"name":name,"args":args}), 200).await["result"].take()
}

#[tokio::test]
async fn health_counts_chunks_per_root_and_excludes_graph_file_nodes() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();

    std::fs::write(first.path().join("lib.rs"), "fn a() {}\nfn b() {}").unwrap();
    std::fs::write(second.path().join("lib.rs"), "fn c() {}").unwrap();

    let config = format!(
        "first\t{}\nsecond\t{}",
        first.path().display(),
        second.path().display()
    );
    let app = codeberg_d::app(&config).unwrap();
    let health = request(&app, "/health", Value::Null, 200).await;

    assert_eq!(health["chunks"], 3);
    assert_eq!(
        health["repos"],
        json!([
            { "key": "first", "ready": true, "chunks": 2 },
            { "key": "second", "ready": true, "chunks": 1 },
        ])
    );
}
