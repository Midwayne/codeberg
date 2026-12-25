use super::request;
use axum::Router;
use serde_json::{json, Value};

#[tokio::test]
async fn resource_history_and_client_validation() {
    let home = tempfile::tempdir().unwrap();
    let app = codeberg_d::monitor(Router::new(), home.path()).unwrap();
    request(&app, "/resources?after=bad", Value::Null, 400).await;
    let mut current = Value::Null;
    for _ in 0..100 {
        current = request(&app, "/resources", Value::Null, 200).await;
        if !current["current"].is_null() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(current["collector"], "daemon");
    assert_eq!(current["history"][0]["processes"], json!([]));

    // One sample cannot measure CPU; report nothing rather than 0%.
    assert!(current["current"]["cpu"]["corePercent"].is_null());
    assert!(current["current"]["processes"][0]["cpuPercent"].is_null());
    assert!(current["current"]["processes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["pid"] == std::process::id()));
    let cursor = current["current"]["timestamp"].as_u64().unwrap();
    let subsequent = request(
        &app,
        &format!("/resources?after={cursor}"),
        Value::Null,
        200,
    )
    .await;
    assert_eq!(subsequent["history"], json!([]));
    request(
        &app,
        "/resources/clients",
        json!({"pid":std::process::id()}),
        400,
    )
    .await;
}
