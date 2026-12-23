mod catalog;
mod graph;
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
