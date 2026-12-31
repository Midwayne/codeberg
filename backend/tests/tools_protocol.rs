#![cfg(unix)]

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use codeberg_d::tool_settings::{private_router, Owner, PrivateControls};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tower::ServiceExt;

fn service(home: &Path) -> Router {
    let controls = Arc::new(PrivateControls::new(home, None));
    private_router(Arc::new(Owner::new(home, controls)))
}

async fn call(app: &Router, input: Value, origin: bool) -> (StatusCode, Value) {
    let mut builder = Request::post("/tools").header("content-type", "application/json");
    if origin {
        builder = builder.header("origin", "null");
    }

    let request = builder.body(Body::from(input.to_string())).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    assert_eq!(response.headers()["cache-control"], "no-store");

    let data = to_bytes(response.into_body(), 65536).await.unwrap();
    (status, serde_json::from_slice(&data).unwrap())
}

#[tokio::test]
async fn only_the_private_environment_action_returns_the_settings_path() {
    let home = tempfile::tempdir().unwrap();
    let app = service(home.path());
    let path = home.path().join("tool-settings.json");

    let input = json!({"action":"update","change":{"browserUse":true,"proactive":true}});
    let (status, saved) = call(&app, input, false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved["browserUse"], true);
    assert!(!saved.to_string().contains(home.path().to_str().unwrap()));

    for action in ["current", "restore"] {
        let (status, body) = call(&app, json!({"action":action}), false).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, saved);
    }

    let (status, values) = call(&app, json!({"action":"environment"}), false).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(values["CODEBERG_BROWSER_SETTINGS_PATH"], json!(path));
    assert_eq!(values["CODEBERG_BROWSER_USE"], "true");
    assert_eq!(values["CODEBERG_PROACTIVE_USE"], "true");
}

#[tokio::test]
async fn reject_foreign_or_ambiguous_commands_before_writing() {
    let home = tempfile::tempdir().unwrap();
    let app = service(home.path());
    let update = json!({"action":"update","change":{"browserUse":true}});

    for (input, origin) in [
        (update.clone(), true),
        (json!({"action":"environment","change":update}), false),
        (
            json!({"action":"update","change":{"action":"environment"}}),
            false,
        ),
        (
            json!({"action":"update","change":{"browserUse":true},"home":"other"}),
            false,
        ),
        (
            json!({"action":"update","change":{"browserUse":true,"padding":"x".repeat(65536)}}),
            false,
        ),
    ] {
        let (status, body) = call(&app, input, origin).await;
        assert!(status.is_client_error());
        assert!(body["code"].is_string());
        assert!(body["message"].is_string());
    }

    assert!(!home.path().join("tool-settings.json").exists());
}

#[tokio::test]
async fn report_committed_disable_separately_from_an_invalid_saved_file() {
    let home = tempfile::tempdir().unwrap();
    let app = service(home.path());
    let path = home.path().join("tool-settings.json");
    fs::write(&path, "{").unwrap();

    let (status, body) = call(&app, json!({"action":"restore"}), false).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "invalid_tool_settings");

    let input = json!({"action":"update","change":{"browserUse":false}});
    let (status, body) = call(&app, input, false).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["code"], "browser_cleanup_unconfirmed");
    assert!(!body.to_string().contains(home.path().to_str().unwrap()));

    let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(saved["browserUse"], false);
}
