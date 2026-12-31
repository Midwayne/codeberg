//! One disposable settings home per input. No client-supplied paths or live controls.
use codeberg_d::managed_search::{project, PublicStatus};
use codeberg_d::tool_settings::{Controls, Operation, Owner, SettingsError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

#[derive(Deserialize)]
pub(super) struct Fixture {
    stored: Option<String>,
    change: Value,
    managed: bool,
}

#[derive(Default)]
struct Calls {
    cancelled: usize,
    enabled: bool,
    operations: Vec<(&'static str, bool)>,
}

struct Simulated {
    managed: bool,
    calls: Mutex<Calls>,
}

impl Controls for Simulated {
    async fn cancel_browsers(&self) -> Result<(), SettingsError> {
        self.calls.lock().unwrap().cancelled += 1;

        Ok(())
    }

    async fn search(&self, operation: Operation) -> Option<PublicStatus> {
        if !self.managed {
            return None;
        }

        let mut calls = self.calls.lock().unwrap();
        let requested = match operation {
            Operation::Configure(enabled) => {
                calls.enabled = enabled;
                calls.operations.push(("PUT", enabled));
                enabled
            }
            Operation::Inspect(enabled) => {
                let current = calls.enabled;
                calls.operations.push(("GET", current));
                enabled
            }
        };

        let body = if calls.enabled {
            r#"{"status":"ready","url":"http://127.0.0.1:1"}"#
        } else {
            r#"{"status":"disabled"}"#
        };

        let reply = serde_json::from_value(json!({"code":200,"body":body})).unwrap();
        Some(project(reply, requested, &super::PRIVATE))
    }
}

fn setup(stored: Option<&str>, managed: bool) -> std::io::Result<(TempDir, Arc<Simulated>)> {
    let home = tempfile::tempdir()?;
    if let Some(contents) = stored {
        fs::write(home.path().join("tool-settings.json"), contents)?;
    }

    let controls = Arc::new(Simulated {
        managed,
        calls: Mutex::default(),
    });
    Ok((home, controls))
}

fn unchanged(path: &Path, stored: Option<&str>) -> std::io::Result<bool> {
    match stored {
        Some(original) => Ok(fs::read_to_string(path)? == original),
        None => Ok(!path.try_exists()?),
    }
}

pub(super) async fn run(input: Fixture) -> Result<Value, Box<dyn std::error::Error>> {
    let (home, controls) = setup(input.stored.as_deref(), input.managed)?;
    let path = home.path().join("tool-settings.json");
    let owner = Owner::new(home.path(), controls.clone());
    let result = owner.update(input.change).await;
    drop(owner);

    let body = match result {
        Ok(body) => body,
        Err(SettingsError::Rejected(reason)) => {
            let calls = controls.calls.lock().unwrap();
            if calls.cancelled != 0 || !calls.operations.is_empty() {
                return Err("rejection triggered a control".into());
            }

            if !unchanged(&path, input.stored.as_deref())? {
                return Err("rejection changed the file".into());
            }
            return Ok(super::rejected(reason));
        }
        Err(_) => return Err("scratch settings commit failed".into()),
    };

    let document = fs::read_to_string(path)?;
    let next: Value = serde_json::from_str(&document)?;
    let reader = Owner::new(home.path(), controls.clone());
    let reopened = reader
        .current()
        .await
        .map_err(|_| "scratch inspection failed")?;

    let calls = controls.calls.lock().unwrap();
    if calls.cancelled != usize::from(next["browserUse"] == false)
        || calls.operations.len() != 2 * usize::from(input.managed)
    {
        return Err("unexpected control calls".into());
    }

    let mut result =
        json!({"status":200,"body":body,"next":next,"document":document,"reopened":reopened});
    match calls.operations.as_slice() {
        [("PUT", enabled), ("GET", current)] if enabled == current => {
            result["configure"] = json!(enabled)
        }
        [] => {}
        _ => return Err("unexpected operation order".into()),
    }

    Ok(result)
}

#[derive(Deserialize)]
pub(super) struct Startup {
    stored: Option<String>,
}

pub(super) async fn restore(input: Startup) -> Result<Value, Box<dyn std::error::Error>> {
    let (home, controls) = setup(input.stored.as_deref(), true)?;
    let owner = Owner::new(home.path(), controls.clone());

    let mut result = match owner.restore().await {
        Ok(restored) => {
            let body = owner
                .current()
                .await
                .map_err(|_| "inspection after restore failed")?;
            if body != restored {
                return Err("worker changed during restore".into());
            }

            json!({"status":200,"body":body})
        }
        Err(SettingsError::Rejected(error)) => super::rejected(error),
        Err(_) => return Err("unexpected restore failure".into()),
    };

    if !unchanged(
        &home.path().join("tool-settings.json"),
        input.stored.as_deref(),
    )? {
        return Err("restore changed the settings file".into());
    }

    let calls = controls.calls.lock().unwrap();
    if calls.cancelled != 0 {
        return Err("restore cancelled browser tasks".into());
    }

    result["calls"] = json!(calls.operations);
    Ok(result)
}
