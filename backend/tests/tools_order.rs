#![cfg(unix)]

use codeberg_d::managed_search::{project, PublicStatus};
use codeberg_d::tool_settings::{Controls, Operation, Owner, SettingsError};
use serde_json::json;
use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::timeout;

#[derive(Default)]
struct Simulated {
    held: Notify,
    resume: Notify,
    calls: Mutex<Vec<&'static str>>,
}

impl Controls for Simulated {
    async fn cancel_browsers(&self) -> Result<(), SettingsError> {
        self.calls.lock().unwrap().push("cancel");

        Ok(())
    }

    async fn search(&self, operation: Operation) -> Option<PublicStatus> {
        match operation {
            Operation::Configure(false) => {
                self.calls.lock().unwrap().push("disable");
                self.held.notify_one();
                self.resume.notified().await;
            }
            Operation::Configure(true) | Operation::Inspect(true) => panic!("unexpected enable"),
            Operation::Inspect(false) => self.calls.lock().unwrap().push("inspect"),
        }

        let reply =
            serde_json::from_value(json!({"code":200,"body":r#"{"status":"disabled"}"#})).unwrap();
        Some(project(reply, false, &[]))
    }
}

#[tokio::test]
async fn disconnected_save_finishes_worker_transition_before_queued_inspection() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("tool-settings.json");
    fs::write(&path, r#"{"webSearch":true,"browserUse":true}"#).unwrap();

    let controls = Arc::new(Simulated::default());
    let owner = Arc::new(Owner::new(home.path(), controls.clone()));
    let writer = owner.clone();
    let request = tokio::spawn(async move {
        writer
            .update(json!({"webSearch":false,"browserUse":false}))
            .await
    });

    timeout(Duration::from_secs(3), controls.held.notified())
        .await
        .unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(saved["webSearch"], false);

    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());

    let read = owner.current();
    tokio::pin!(read);
    assert!(timeout(Duration::from_millis(100), &mut read)
        .await
        .is_err());
    assert_eq!(*controls.calls.lock().unwrap(), ["cancel", "disable"]);

    controls.resume.notify_one();
    let status = timeout(Duration::from_secs(3), read)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(status["status"], "disabled");
    assert_eq!(
        *controls.calls.lock().unwrap(),
        ["cancel", "disable", "inspect"]
    );
}

#[tokio::test]
async fn refused_storage_skips_effects_and_leaves_the_queue_usable() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("tool-settings.json");
    fs::create_dir(&path).unwrap();

    let controls = Arc::new(Simulated::default());
    let owner = Owner::new(home.path(), controls.clone());
    let change = json!({"webSearch": false});

    let result = timeout(Duration::from_secs(3), owner.update(change.clone()))
        .await
        .unwrap();
    assert!(matches!(result, Err(SettingsError::Storage)));
    assert!(controls.calls.lock().unwrap().is_empty());
    assert!(path.is_dir());

    fs::remove_dir(path).unwrap();
    controls.resume.notify_one();
    let saved = timeout(Duration::from_secs(3), owner.update(change))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(saved["status"], "disabled");
    assert_eq!(*controls.calls.lock().unwrap(), ["cancel", "disable"]);
}

#[tokio::test]
async fn turn_configuration_waits_for_the_previous_save_and_uses_the_saved_path() {
    let home = tempfile::tempdir().unwrap();
    let controls = Arc::new(Simulated::default());
    let owner = Arc::new(Owner::new(home.path(), controls.clone()));

    let writer = owner.clone();
    let save = tokio::spawn(async move {
        writer
            .update(json!({"webSearch": false, "proactive":true}))
            .await
    });
    timeout(Duration::from_secs(3), controls.held.notified())
        .await
        .unwrap();

    let turn = owner.environment();
    tokio::pin!(turn);
    assert!(timeout(Duration::from_millis(100), &mut turn)
        .await
        .is_err());
    assert_eq!(*controls.calls.lock().unwrap(), ["cancel", "disable"]);

    controls.resume.notify_one();
    save.await.unwrap().unwrap();

    controls.resume.notify_one();
    let values = timeout(Duration::from_secs(3), turn).await.unwrap();
    assert_eq!(values["CODEBERG_PROACTIVE_USE"], "true");
    assert_eq!(
        values["CODEBERG_BROWSER_SETTINGS_PATH"],
        home.path().join("tool-settings.json").to_str().unwrap()
    );
    assert_eq!(
        *controls.calls.lock().unwrap(),
        ["cancel", "disable", "disable"]
    );
}

#[tokio::test]
async fn malformed_settings_disable_turn_tools_without_configuring_search() {
    let home = tempfile::tempdir().unwrap();
    let path = home.path().join("tool-settings.json");
    fs::write(&path, "{").unwrap();

    let controls = Arc::new(Simulated::default());
    let owner = Owner::new(home.path(), controls.clone());
    let values = timeout(Duration::from_secs(3), owner.environment())
        .await
        .unwrap();

    for key in [
        "CODEBERG_WEB_SEARCH_USE",
        "CODEBERG_BROWSER_USE",
        "CODEBERG_BROWSER_VISION",
        "CODEBERG_PROACTIVE_USE",
    ] {
        assert_eq!(values[key], "false");
    }
    assert!(values["CODEBERG_SEARXNG_URL"].is_empty());
    assert!(controls.calls.lock().unwrap().is_empty());
    assert_eq!(fs::read_to_string(path).unwrap(), "{");
}
