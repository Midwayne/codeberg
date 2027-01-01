use super::router;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;
use tower::ServiceExt;

async fn get(root: &Path, path: &str) -> Response {
    let request = Request::builder()
        .uri(path)
        .header("host", "127.0.0.1:48088")
        .body(Body::empty())
        .unwrap();

    router(root.join("absent.sock"), 48088, Some(root.to_owned()))
        .oneshot(request)
        .await
        .unwrap()
}

#[tokio::test]
async fn serves_deep_links_and_immutable_assets_without_the_agent() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("index.html"), "shell").unwrap();
    fs::write(root.join("assets/a b.js"), "script").unwrap();

    for path in ["/", "/docs/storage?from=setup", "/canvas"] {
        let response = get(root, path).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-cache");
        assert_eq!(
            response.headers()["content-type"],
            "text/html; charset=utf-8"
        );
        assert_eq!(
            response.headers().contains_key("content-security-policy"),
            path == "/canvas"
        );
        assert_eq!(to_bytes(response.into_body(), 64).await.unwrap(), "shell");
    }

    let asset = get(root, "/assets/a%20b.js?v=1").await;
    assert_eq!(
        asset.headers()["content-type"],
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        asset.headers()["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(to_bytes(asset.into_body(), 64).await.unwrap(), "script");

    assert_eq!(
        get(root, "/assets/stale.js").await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(root, "/api/sessions").await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn rejects_escapes_and_symlinks_even_with_a_missing_index() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("ui");
    fs::create_dir(&root).unwrap();
    fs::write(directory.path().join("private"), "private").unwrap();
    symlink(directory.path(), root.join("link")).unwrap();

    for path in ["/%2e%2e/private", "/..%2fprivate", "/link/private", "/%00"] {
        assert_eq!(get(&root, path).await.status(), StatusCode::NOT_FOUND);
    }

    assert_eq!(
        get(&root, "/docs").await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
}
