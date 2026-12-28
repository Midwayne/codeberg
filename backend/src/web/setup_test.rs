use super::bind;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use tower::ServiceExt;

#[tokio::test]
async fn empty_setup_requires_negotiation_and_rechecks_both_files() {
    let home = tempfile::tempdir().unwrap();
    fs::set_permissions(home.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let socket = home.path().join("absent");
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let args = [
        socket.into_os_string(),
        port.to_string().into(),
        "--local-projects-v1".into(),
        "--empty-setup-v1".into(),
    ];
    let browser = bind(args.clone().into_iter().take(3), home.path())
        .await
        .unwrap();
    let fallback = browser.router;
    drop(browser.listener);
    let browser = bind(args.into_iter(), home.path()).await.unwrap();
    let router = browser.router;
    let get = || {
        Request::get("/api/setup")
            .header("host", format!("127.0.0.1:{port}"))
            .body(Body::empty())
            .unwrap()
    };

    let delegated = fallback.oneshot(get()).await.unwrap();
    assert_eq!(delegated.status(), StatusCode::SERVICE_UNAVAILABLE);

    let response = router.clone().oneshot(get()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "no-store");

    let body = to_bytes(response.into_body(), 2048).await.unwrap();
    let status: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(status["ready"], false);
    assert_eq!(status["reason"], "no-model");
    assert_eq!(status["providers"], json!([]));

    for name in ["models.yml", "model-settings.json"] {
        let path = home.path().join(name);
        fs::write(&path, "invalid").unwrap();

        let response = router.clone().oneshot(get()).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        fs::remove_file(path).unwrap();
    }

    let link = home.path().join("models.yml");
    symlink("missing", &link).unwrap();
    let response = router.clone().oneshot(get()).await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    fs::remove_file(link).unwrap();

    let response = router.oneshot(get()).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}
