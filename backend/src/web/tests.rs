use super::router;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use hyper::body::Body as _;
use std::pin::Pin;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::timeout;
use tower::ServiceExt;

fn browser() -> axum::http::request::Builder {
    Request::builder()
        .uri("/api/chat/seed/stream?after=2")
        .header("host", "127.0.0.1:48088")
}

async fn accept(listener: UnixListener) -> (UnixStream, String) {
    let (mut socket, _) = listener.accept().await.unwrap();
    let mut bytes = Vec::new();

    while !bytes.ends_with(b"\r\n\r\n") {
        bytes.push(socket.read_u8().await.unwrap());
    }

    (socket, String::from_utf8(bytes).unwrap())
}

#[tokio::test]
async fn preserves_cursor_and_project_and_closes_silent_stream_on_disconnect() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("private");
    let listener = UnixListener::bind(&path).unwrap();
    let request = browser()
        .header("origin", "http://127.0.0.1:48088")
        .header("x-codeberg-project", "one")
        .body(Body::empty())
        .unwrap();

    let peer = tokio::spawn(async move {
        let (mut socket, headers) = accept(listener).await;
        assert!(headers.starts_with("GET /api/chat/seed/stream?after=2 HTTP/1.1\r\n"));
        assert!(headers.contains("host: 127.0.0.1:48088\r\n"));
        assert!(headers.contains("origin: http://127.0.0.1:48088\r\n"));
        assert!(headers.contains("x-codeberg-project: one\r\n"));

        socket
            .write_all(
                b"HTTP/1.1 200 OK\r\nConnection: close\r\nX-Codeberg-Run: abc\r\n\r\ndata: 1\n\n",
            )
            .await
            .unwrap();

        let mut buf = [0];
        assert_eq!(socket.read(&mut buf).await.unwrap(), 0);
    });

    timeout(Duration::from_secs(3), async {
        let response = router(path, 48088, None).oneshot(request).await.unwrap();
        assert_eq!(response.headers()["x-codeberg-run"], "abc");
        assert!(!response.headers().contains_key("connection"));

        let mut stream = response.into_body();
        let first = std::future::poll_fn(|cx| Pin::new(&mut stream).poll_frame(cx)).await;
        assert_eq!(first.unwrap().unwrap().into_data().unwrap(), "data: 1\n\n");

        drop(stream);
        peer.await.unwrap();
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn rejects_foreign_hosts_and_connection_overrides_before_connecting() {
    let directory = tempfile::tempdir().unwrap();
    let app = router(directory.path().join("absent"), 48088, None);

    for request in [
        Request::builder()
            .uri("/")
            .header("host", "foreign.example"),
        browser().header("connection", "x-codeberg-project"),
        browser().method("CONNECT"),
    ] {
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    let request = browser().body(Body::empty()).unwrap();
    let response = app.oneshot(request).await.unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body = to_bytes(response.into_body(), 1024).await.unwrap();
    let error: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(error["code"], "web_unavailable");
}

#[tokio::test]
async fn stalled_browser_applies_backpressure_until_it_reads() {
    const SIZE: usize = 8 * 1024 * 1024;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("private");
    let listener = UnixListener::bind(&path).unwrap();

    let mut peer = tokio::spawn(async move {
        let (mut socket, _) = accept(listener).await;
        let headers = format!("HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\n\r\n");
        socket.write_all(headers.as_bytes()).await.unwrap();
        socket.write_all(&vec![7; SIZE]).await.unwrap();
    });

    let request = browser().body(Body::empty()).unwrap();
    let response = timeout(
        Duration::from_secs(3),
        router(path, 48088, None).oneshot(request),
    )
    .await
    .unwrap()
    .unwrap();

    assert!(timeout(Duration::from_millis(100), &mut peer)
        .await
        .is_err());

    let body = timeout(Duration::from_secs(5), to_bytes(response.into_body(), SIZE))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(body.len(), SIZE);
    assert!(body.iter().all(|byte| *byte == 7));
    peer.await.unwrap();
}
