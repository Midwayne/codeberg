use super::router;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use axum::{Extension, Router};
use serde_json::{json, Value};
use std::fs;
use tower::ServiceExt;

async fn status(web: &Router, id: Option<&str>) -> Response {
    let mut request = Request::get("/api/project/status").header("host", "localhost:48088");
    if let Some(id) = id {
        request = request.header("x-codeberg-project", id);
    }

    web.clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn serves_selected_and_default_project_health_and_rejects_missing_selections() {
    let home = tempfile::tempdir().unwrap();
    let (api, registry) = codeberg_d::startup_with_registry(home.path(), "", None).unwrap();
    let web = router(home.path().join("absent"), 48088, None).layer(Extension(registry));

    assert_eq!(status(&web, None).await.status(), StatusCode::NOT_FOUND);

    let mut ids = Vec::new();
    for name in ["first", "second"] {
        let root = home.path().join(name);
        fs::create_dir(&root).unwrap();
        fs::write(root.join(format!("{name}.rs")), "fn project() {}").unwrap();

        let request = Request::post("/projects")
            .body(Body::from(json!({"root":root}).to_string()))
            .unwrap();
        let response = api.clone().oneshot(request).await.unwrap();
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();

        ids.push(body["id"].as_str().unwrap().to_owned());
    }

    let (first, second) = tokio::join!(status(&web, None), status(&web, Some(&ids[1])));
    for (response, name) in [(first, "first"), (second, "second")] {
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(body["repos"][0]["key"], name);
    }

    fs::rename(home.path().join("second"), home.path().join("gone")).unwrap();
    let offline = status(&web, Some(&ids[1])).await;
    assert_eq!(offline.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        offline.headers()["content-type"],
        "text/plain; charset=utf-8"
    );

    let missing = status(&web, Some("../projects")).await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn defers_health_to_the_agent_until_all_deletions_finish() {
    let home = tempfile::tempdir().unwrap();
    let (_, registry) = codeberg_d::startup_with_registry(home.path(), "", None).unwrap();
    let deletions = super::projects::Deletions::default();
    let delete = Request::delete("/api/projects/p-0000000000000001")
        .body(Body::empty())
        .unwrap();
    let mut poll = Request::get("/api/project/status")
        .body(Body::empty())
        .unwrap();
    poll.extensions_mut().insert(registry);

    let first = deletions.track(&delete).unwrap();
    let second = deletions.track(&delete).unwrap();

    drop(first);
    assert!(super::projects::route(&mut poll, &deletions)
        .await
        .is_none());

    drop(second);
    let response = super::projects::route(&mut poll, &deletions).await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
