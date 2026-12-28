use super::writer;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use sha2::{Digest, Sha256};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use tower::ServiceExt;

fn put(prior: &str, data: &str) -> Request<Body> {
    Request::put("/model-settings")
        .header("x-codeberg-prior", prior)
        .body(Body::from(data.to_owned()))
        .unwrap()
}

#[tokio::test]
async fn only_one_competing_commit_can_replace_the_same_revision() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("model-settings.json");
    let app = writer::router(home.path());
    let original = r#"{"chat":{},"learning":{}}"#;

    let response = app.clone().oneshot(put("missing", original)).await.unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let revision = format!("{:x}", Sha256::digest(original));
    let first = r#"{"chat":{},"learning":{},"extension":1}"#;
    let second = r#"{"chat":{},"learning":{},"extension":2}"#;
    let (a, b) = tokio::join!(
        app.clone().oneshot(put(&revision, first)),
        app.clone().oneshot(put(&revision, second))
    );
    let mut statuses = [a.unwrap().status(), b.unwrap().status()];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);

    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved == first || saved == second);
    let revision = format!("{:x}", Sha256::digest(&saved));
    let bad = app.oneshot(put(&revision, "{")).await.unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    assert_eq!(fs::read_to_string(path).unwrap(), saved);
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
}

#[tokio::test]
async fn refuses_symlinks_and_does_not_replace_a_corrupt_predecessor() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("model-settings.json");
    let original = home.path().join("original");
    let replacement = r#"{"chat":{},"learning":{}}"#;
    let app = writer::router(home.path());

    fs::write(&original, "broken").unwrap();
    symlink(&original, &path).unwrap();
    let response = app
        .clone()
        .oneshot(put("missing", replacement))
        .await
        .unwrap();
    assert!(response.status().is_server_error());
    assert!(path.is_symlink());
    assert_eq!(fs::read_to_string(&original).unwrap(), "broken");

    fs::remove_file(&path).unwrap();
    fs::rename(original, &path).unwrap();
    let revision = format!("{:x}", Sha256::digest(b"broken"));
    let rejected = app.oneshot(put(&revision, replacement)).await.unwrap();
    assert_eq!(rejected.status(), StatusCode::CONFLICT);
    assert_eq!(fs::read_to_string(path).unwrap(), "broken");
}
