//! Exercise a disposable owner against the Go test controller's held shutdown.
use codeberg_d::managed_search::{PublicStatus, SearchBridge};
use codeberg_d::tool_settings::{Controls, Operation, Owner, SettingsError};
use serde_json::json;
use std::io::{self, Write};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};

struct TestControls {
    bridge: SearchBridge,
    disabling: Notify,
}

impl Controls for TestControls {
    // No browser tasks exist in the scratch home.
    async fn cancel_browsers(&self) -> Result<(), SettingsError> {
        Ok(())
    }

    async fn search(&self, operation: Operation) -> Option<PublicStatus> {
        if matches!(operation, Operation::Configure(false)) {
            self.disabling.notify_one();
        }

        Some(self.bridge.request(operation).await)
    }
}

async fn ready(owner: &Owner<TestControls>) -> Result<(), &'static str> {
    loop {
        let snapshot = owner.current().await.map_err(|_| "inspection failed")?;
        match snapshot["status"].as_str() {
            Some("ready") => return Ok(()),
            Some("starting") => sleep(Duration::from_millis(10)).await,
            _ => return Err("worker unavailable"),
        }
    }
}

pub(super) async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let home = tempfile::tempdir()?;
    let controls = Arc::new(TestControls {
        bridge: SearchBridge::read(io::stdin().lock())?,
        disabling: Notify::new(),
    });
    let owner = Arc::new(Owner::new(home.path(), controls.clone()));

    owner
        .update(json!({"webSearch":true}))
        .await
        .map_err(|_| "enable failed")?;
    timeout(Duration::from_secs(2), ready(&owner)).await??;

    let active = owner.environment().await;
    if active["CODEBERG_WEB_SEARCH_USE"] != "true"
        || active["CODEBERG_SEARXNG_URL"] != "http://127.0.0.1:1"
    {
        return Err("missing managed worker in active turn".into());
    }

    let writer = owner.clone();
    let save = tokio::spawn(async move { writer.update(json!({"webSearch":false})).await });
    timeout(Duration::from_secs(2), controls.disabling.notified()).await?;
    save.abort();
    if !save.await.is_err_and(|error| error.is_cancelled()) {
        return Err("save did not remain pending".into());
    }

    let inspection = owner.current();
    tokio::pin!(inspection);
    if timeout(Duration::from_millis(100), &mut inspection)
        .await
        .is_ok()
    {
        return Err("inspection overtook shutdown".into());
    }

    // The test controller releases Stop only after observing this signal.
    println!("queued");
    io::stdout().flush()?;

    let status = inspection.await.map_err(|_| "inspection failed")?;
    if status["status"] != "disabled" || status["webSearch"] != false {
        return Err("inconsistent final state".into());
    }

    let stopped = owner.environment().await;
    if stopped["CODEBERG_WEB_SEARCH_USE"] != "false" || !stopped["CODEBERG_SEARXNG_URL"].is_empty()
    {
        return Err("stale worker after shutdown".into());
    }

    println!("disabled");
    Ok(())
}
