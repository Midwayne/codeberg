//! One disposable settings home per input. No client-supplied paths or live controls.
use codeberg_d::managed_search::{project, PublicStatus};
use codeberg_d::tool_settings::{Controls, Operation, Owner, SettingsError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::fs;
use std::sync::{Arc, Mutex};

#[derive(Deserialize)]
pub(super) struct Fixture {
    stored: Option<String>,
    change: Value,
    managed: bool,
}

#[derive(Default)]
struct Calls {
    cancelled: usize,
    configure: Vec<bool>,
    inspections: usize,
}

struct Simulated {
    managed: bool,
    calls: Mutex<Calls>,
}

impl Controls for Simulated {
    async fn cancel_browsers(&self) {
        self.calls.lock().unwrap().cancelled += 1;
    }

    async fn search(&self, operation: Operation) -> Option<PublicStatus> {
        if !self.managed {
            return None;
        }

        let mut calls = self.calls.lock().unwrap();
        let requested = match operation {
            Operation::Configure(enabled) => {
                calls.configure.push(enabled);
                enabled
            }
            Operation::Inspect(enabled) => {
                calls.inspections += 1;
                enabled
            }
        };

        let body = if calls.configure.last() == Some(&true) {
            r#"{"status":"ready","url":"http://127.0.0.1:1"}"#
        } else {
            r#"{"status":"disabled"}"#
        };

        let reply = serde_json::from_value(json!({"code":200,"body":body})).unwrap();
        Some(project(reply, requested, &super::PRIVATE))
    }
}

pub(super) async fn run(input: Fixture) -> Result<Value, Box<dyn std::error::Error>> {
    let home = tempfile::tempdir()?;
    let path = home.path().join("tool-settings.json");
    if let Some(stored) = &input.stored {
        fs::write(&path, stored)?;
    }

    let controls = Arc::new(Simulated {
        managed: input.managed,
        calls: Mutex::default(),
    });
    let owner = Owner::new(home.path(), controls.clone());
    let result = owner.update(input.change).await;
    drop(owner);

    let body = match result {
        Ok(body) => body,
        Err(SettingsError::Rejected(reason)) => {
            let calls = controls.calls.lock().unwrap();
            if calls.cancelled != 0 || !calls.configure.is_empty() || calls.inspections != 0 {
                return Err("rejection triggered a control".into());
            }
            let unchanged = match input.stored {
                Some(stored) => fs::read_to_string(&path)? == stored,
                None => !path.try_exists()?,
            };
            if !unchanged {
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
        || calls.configure.len() != usize::from(input.managed)
        || calls.inspections != usize::from(input.managed)
    {
        return Err("unexpected control calls".into());
    }

    let mut result =
        json!({"status":200,"body":body,"next":next,"document":document,"reopened":reopened});
    if let Some(enabled) = calls.configure.first() {
        result["configure"] = json!(enabled);
    }

    Ok(result)
}
