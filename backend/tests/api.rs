use axum::{
    body::{to_bytes, Body},
    http::Request,
    Router,
};
use serde_json::{json, Value};
use std::fs;
use tower::ServiceExt;

async fn request(app: &Router, path: &str, body: Value, status: u16) -> Value {
    let req = Request::builder()
        .uri(path)
        .method(if body.is_null() { "GET" } else { "POST" })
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
async fn multi_root_lookup_round_trip() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(a.path().join("a.go"), "package main\nfunc Hello() {}\n").unwrap();
    fs::write(b.path().join("a.py"), "def hello():\n    return 4\n").unwrap();
    let app = codeberg_d::app(&format!(
        "a\t{}\nb\t{}",
        a.path().display(),
        b.path().display()
    ))
    .unwrap();

    let hits = call(&app, "find_symbol", json!({"name":"HELLO"})).await;
    assert_eq!(hits.as_array().unwrap().len(), 2);
    let outline = call(&app, "file_outline", json!({"repo":"a","path":"a.go"})).await;
    assert_eq!(outline[0]["symbol"], "Hello");
    let body = call(&app, "get_chunk", json!({"repo":"a","id":outline[0]["id"]})).await;
    assert_eq!(body["body"], "func Hello() {}");
    assert_eq!(body["start_line"], 2);
}

#[tokio::test]
async fn file_ranges_and_limits() {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("f"), "hello world\nsecond\n").unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();

    let data = call(
        &app,
        "read_file",
        json!({"path":"f","start_line":2,"end_line":2}),
    )
    .await;
    assert_eq!(
        data,
        json!({"content":"second","start_line":2,"end_line":2,"total_lines":3})
    );
    assert_eq!(
        call(&app, "wc", json!({"path":"f"})).await,
        json!({"words":3,"bytes":19,"lines":2})
    );
    assert_eq!(
        call(&app, "tail", json!({"path":"f","lines":1})).await["content"],
        "second"
    );
    assert_eq!(
        call(&app, "grep", json!({"pattern":"^sec"})).await[0]["line"],
        2
    );
}

#[tokio::test]
async fn rejects_escape_and_invalid_requests() {
    let root = tempfile::tempdir().unwrap();
    let app = codeberg_d::app(&format!("a\t{}", root.path().display())).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.path().parent().unwrap(), root.path().join("link")).unwrap();
    for path in ["../x", "/", "link"] {
        if path == "link" && !cfg!(unix) {
            continue;
        }
        let err = request(
            &app,
            "/tools/call",
            json!({"name":"read_file","args":{"path":path}}),
            403,
        )
        .await;
        assert_eq!(err["code"], "FORBIDDEN");
    }

    for (url, status, code) in [
        ("/search", 400, "MISSING_QUERY"),
        ("/search?q=q&k=0", 400, "INVALID_K"),
        ("/search?q=q", 501, "NOT_IMPLEMENTED"),
    ] {
        assert_eq!(request(&app, url, Value::Null, status).await["code"], code);
    }
    assert_eq!(
        request(&app, "/tools/call", json!({"name":"search","args":{}}), 404).await["code"],
        "NOT_FOUND"
    );
}
