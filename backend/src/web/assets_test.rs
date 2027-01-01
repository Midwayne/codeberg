use super::assets;
use axum::body::to_bytes;
use axum::http::StatusCode;
use std::fs;

#[tokio::test]
async fn serves_deep_links_and_immutable_assets_directly() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();

    fs::create_dir(root.join("assets")).unwrap();
    fs::write(root.join("index.html"), "shell").unwrap();
    fs::write(root.join("assets/a b.js"), "script").unwrap();

    for path in ["/", "/docs/storage", "/canvas"] {
        let response = assets::serve(root.to_owned(), path).await.unwrap();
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

    let asset = assets::serve(root.to_owned(), "/assets/a%20b.js")
        .await
        .unwrap();
    assert_eq!(
        asset.headers()["content-type"],
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        asset.headers()["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(to_bytes(asset.into_body(), 64).await.unwrap(), "script");

    let missing_asset = assets::serve(root.to_owned(), "/assets/stale.js")
        .await
        .unwrap();
    assert_eq!(missing_asset.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rejects_traversal_and_returns_none_for_missing_index() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("ui");

    fs::create_dir(&root).unwrap();
    fs::write(directory.path().join("private"), "private").unwrap();

    for path in ["/%2e%2e/private", "/..%2fprivate", "/%00"] {
        let response = assets::serve(root.clone(), path).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    assert!(assets::serve(root, "/docs").await.is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn rejects_symlinks_even_with_a_missing_index() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("ui");

    fs::create_dir(&root).unwrap();
    fs::write(directory.path().join("private"), "private").unwrap();
    std::os::unix::fs::symlink(directory.path(), root.join("link")).unwrap();

    let response = assets::serve(root.clone(), "/link/private").await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    assert!(assets::serve(root, "/docs").await.is_none());
}
