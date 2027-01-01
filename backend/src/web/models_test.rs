use super::{bind, models::CatalogFiles, projects};
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use axum::{Extension, Router};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use tower::ServiceExt;

async fn get(web: &Router, port: u16, path: &str, project: Option<&str>) -> Response {
    let mut request = Request::get(path).header("host", format!("localhost:{port}"));
    if let Some(id) = project {
        request = request.header("x-codeberg-project", id);
    }

    web.clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn delegates_until_published_and_rechecks_catalog_choices_and_project() {
    let home = tempfile::tempdir().unwrap();
    let private = tempfile::tempdir().unwrap();
    fs::set_permissions(private.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let args = [
        private.path().join("absent").into_os_string(),
        port.to_string().into(),
        "--local-projects-v1".into(),
        "--model-catalog-v1".into(),
    ];
    let browser = bind(args.into_iter(), home.path()).await.unwrap();
    let (api, registry) = codeberg_d::startup_with_registry(home.path(), "", None).unwrap();
    let web = browser.router.layer(Extension(registry.clone()));
    let setup = || get(&web, port, "/api/setup", None);
    let models = || get(&web, port, "/api/models", None);
    let delegated = StatusCode::SERVICE_UNAVAILABLE;

    assert_eq!(setup().await.status(), delegated);

    let source = home.path().join("models.yml");
    fs::write(&source, "catalog").unwrap();
    let fixture: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/model-settings.json")).unwrap();
    let snapshot = json!({
        "source": format!("{:x}", Sha256::digest(b"catalog")),
        "defaults": fixture["defaults"],
    });
    fs::write(private.path().join("models-v1.json"), snapshot.to_string()).unwrap();

    assert_eq!(setup().await.status(), StatusCode::OK);
    assert_eq!(models().await.status(), delegated);

    let root = home.path().join("sample");
    fs::create_dir(&root).unwrap();
    let add = Request::post("/projects")
        .body(Body::from(json!({"root": root}).to_string()))
        .unwrap();
    assert_eq!(
        api.oneshot(add).await.unwrap().status(),
        StatusCode::CREATED
    );
    assert_eq!(
        get(&web, port, "/api/models", Some("unknown"))
            .await
            .status(),
        delegated
    );

    let deletions = projects::Deletions::default();
    let delete = Request::delete("/api/projects/selected")
        .body(Body::empty())
        .unwrap();
    let guard = deletions.track(&delete).unwrap();
    let mut request = Request::get("/api/models").body(Body::empty()).unwrap();
    request.extensions_mut().insert(registry);
    request.extensions_mut().insert(CatalogFiles {
        home: home.path().to_owned(),
        snapshot: private.path().join("models-v1.json"),
    });

    assert!(projects::route(&mut request, &deletions).await.is_none());
    drop(guard);
    assert!(projects::route(&mut request, &deletions).await.is_some());

    let choices = home.path().join("model-settings.json");
    for case in fixture["cases"].as_array().unwrap() {
        fs::write(&choices, case["saved"].to_string()).unwrap();
        let response = models().await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "no-store");

        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["chat"], case["expected"]["chat"]);
    }

    fs::write(&choices, "{").unwrap();
    assert_eq!(setup().await.status(), delegated);
    assert_eq!(models().await.status(), delegated);

    fs::remove_file(choices).unwrap();
    fs::write(&source, "changed").unwrap();
    assert_eq!(models().await.status(), delegated);
    assert_eq!(setup().await.status(), delegated);
}
