use super::{call, request};
use axum::{body::Body, http::Request};
use serde_json::{json, Value};
use std::fs;
use tower::ServiceExt;

#[tokio::test]
async fn catalog_isolates_routes_persists_and_rediscovers() {
    let home = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("child")).unwrap();
    fs::write(root.path().join("child/Cargo.toml"), "").unwrap();
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    assert_eq!(
        request(&app, "/health", Value::Null, 200).await["status"],
        "idle"
    );
    let body = json!({"root":root.path(),"name":" first "});
    let p = request(&app, "/projects", body.clone(), 201).await;
    assert_eq!(p["name"], "first");
    assert_eq!(p["roots"][1]["key"], "child");
    assert_eq!(
        request(&app, "/projects", body, 409).await["project"]["id"],
        p["id"]
    );
    let id = p["id"].as_str().unwrap();
    let other = tempfile::tempdir().unwrap();
    let second = request(&app, "/projects", json!({"root":other.path()}), 201).await;
    let route = format!("/projects/{}/tools/call", second["id"].as_str().unwrap());
    let repos = request(&app, &route, json!({"name":"repos"}), 200).await;
    assert_eq!(
        repos["result"][0]["root"],
        json!(other.path().canonicalize().unwrap())
    );
    assert_eq!(
        call(&app, "repos", json!({})).await[0]["root"],
        json!(root.path().canonicalize().unwrap())
    );

    drop(app);
    fs::create_dir(root.path().join("next")).unwrap();
    fs::write(root.path().join("next/go.mod"), "").unwrap();
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    let projects = request(&app, "/projects", Value::Null, 200).await;
    assert_eq!(projects["defaultId"], id);
    assert_eq!(
        projects["projects"][0]["roots"].as_array().unwrap().len(),
        3
    );
    assert_eq!(projects["vectorsEnabled"], false);

    let req = Request::patch(format!("/projects/{id}"))
        .header("origin", "https://example.org")
        .header("host", "localhost")
        .body(Body::from(r#"{"name":"unsafe"}"#))
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), 403);
}

#[tokio::test]
async fn startup_roots_have_project_routes_and_stable_ids() {
    let home = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let roots = format!("app\t{}", dir.path().display());
    let app = codeberg_d::startup(home.path(), &roots, None).unwrap();
    let cat = request(&app, "/projects", Value::Null, 200).await;
    let id = cat["defaultId"].as_str().unwrap();
    assert_eq!(id.len(), 18);
    let route = format!("/projects/{id}/health");
    assert_eq!(
        request(&app, &route, Value::Null, 200).await["repos"][0]["key"],
        "app"
    );
    drop(app);
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    assert_eq!(
        request(&app, "/projects", Value::Null, 200).await["defaultId"],
        id
    );
}

#[tokio::test]
async fn picker_validates_method_origin_and_initial_path_before_launch() {
    let home = tempfile::tempdir().unwrap();
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    let url = "/projects/pick-directory";
    request(&app, url, Value::Null, 405).await;
    request(&app, url, json!({"initialPath":"relative"}), 400).await;
    let req = Request::post(url)
        .header("origin", "https://example.org")
        .body(Body::empty())
        .unwrap();
    assert_eq!(app.oneshot(req).await.unwrap().status(), 403);
}

// Same positive and decoy providers as core/cmd/cberg-index/test/test_workspace_graph.c.
#[tokio::test]
async fn remove_legacy_project_index_and_optionally_history() {
    for mode in ["index", "all"] {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let source = tmp.path().join("source");
        fs::create_dir_all(&source).unwrap();
        let app = codeberg_d::catalog(&home, None).unwrap();
        let added = request(&app, "/projects", json!({"root":source}), 201).await;
        let id = added["id"].as_str().unwrap();
        let dir = home.join("projects").join(id);
        fs::create_dir_all(dir.join("index")).unwrap();
        fs::write(dir.join("index/codeberg.usearch.chunks"), "old").unwrap();
        fs::write(dir.join("rust-index.rust-v1"), "new").unwrap();
        fs::write(dir.join("history"), "chat").unwrap();
        let res = app
            .oneshot(
                Request::delete(format!("/projects/{id}"))
                    .body(Body::from(json!({"mode":mode}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), 200);
        assert!(!dir.join("index").exists() && !dir.join("rust-index.rust-v1").exists());
        assert_eq!(dir.join("history").exists(), mode == "index");
        assert!(source.is_dir());
    }
}

#[tokio::test]
async fn project_health_reports_missing_root_and_recovers() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("checkout");
    fs::create_dir(&dir).unwrap();
    let app = codeberg_d::catalog(home.path(), None).unwrap();
    let project = request(&app, "/projects", json!({"root":dir}), 201).await;
    let path = format!("/projects/{}/health", project["id"].as_str().unwrap());
    fs::remove_dir(&dir).unwrap();
    let health = request(&app, &path, Value::Null, 503).await;
    assert_eq!(health["ready"], false);
    assert_eq!(health["status"], "error");
    fs::create_dir(&dir).unwrap();
    request(&app, &path, Value::Null, 200).await;
}

#[test]
fn reject_unsafe_legacy_migration_owner() {
    let home = tempfile::tempdir().unwrap();
    fs::write(
        home.path().join("projects.json"),
        json!({"version":1,"defaultId":"","legacyId":"../outside","projects":[]}).to_string(),
    )
    .unwrap();
    assert!(codeberg_d::catalog(home.path(), None).is_err());
}
