use super::router;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Extension;
use serde_json::{json, Value};
use std::fs;
use tower::ServiceExt;

#[tokio::test]
async fn browser_tracks_committed_changes_without_exposing_browser_paths_on_search() {
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("project");
    fs::create_dir(&project).unwrap();

    let (api, registry) = codeberg_d::startup_with_registry(home.path(), "", None).unwrap();
    let web = router(home.path().join("absent"), 48088, None).layer(Extension(registry.clone()));
    let read = || {
        Request::get("/api/projects")
            .header("host", "127.0.0.1:48088")
            .body(Body::empty())
            .unwrap()
    };

    let before = web.clone().oneshot(read()).await.unwrap();
    assert_eq!(before.status(), StatusCode::OK);
    assert_eq!(before.headers()["cache-control"], "no-store");
    assert_eq!(
        before.headers()["content-type"],
        "application/json; charset=utf-8"
    );

    let add = || {
        Request::post("/projects")
            .body(Body::from(json!({"root": project}).to_string()))
            .unwrap()
    };
    assert_eq!(
        api.clone().oneshot(add()).await.unwrap().status(),
        StatusCode::CREATED
    );
    assert_eq!(
        api.clone().oneshot(add()).await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(registry.generation(), 1);

    let request = Request::get("/projects").body(Body::empty()).unwrap();
    let search = api.oneshot(request).await.unwrap();
    let mut expected: Value =
        serde_json::from_slice(&to_bytes(search.into_body(), 8192).await.unwrap()).unwrap();
    assert!(expected.get("catalogPath").is_none());
    assert!(expected["projects"][0].get("configDirectory").is_none());

    let id = expected["defaultId"].as_str().unwrap().to_owned();
    expected["catalogPath"] = json!(home.path().join("projects.json"));
    expected["projects"][0]["configDirectory"] = json!(home.path().join("projects").join(id));

    let response = web.oneshot(read()).await.unwrap();
    let actual: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(actual, expected);
}

#[tokio::test]
async fn replaces_browser_generation_before_private_dispatch() {
    let home = tempfile::tempdir().unwrap();
    let (_, registry) = codeberg_d::startup_with_registry(home.path(), "", None).unwrap();
    let mut request = Request::get("/api/sessions")
        .header("x-codeberg-catalog-generation", "99")
        .body(Body::empty())
        .unwrap();

    request.extensions_mut().insert(registry);
    assert!(super::projects::route(&mut request, &Default::default())
        .await
        .is_none());
    assert_eq!(request.headers()["x-codeberg-catalog-generation"], "0");
}
