use crate::startup_with_registry;
use axum::http::Method;
use serde_json::json;
use std::sync::mpsc;
use tokio::{runtime::Builder, task::spawn_blocking};

#[test]
fn cancelled_queued_citation_holds_project_until_worker_returns() {
    let pool = Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();

    pool.block_on(queued_citation());
}

async fn queued_citation() {
    let home = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    let (_, registry) = startup_with_registry(home.path(), "", None).unwrap();

    let id = {
        let mut manager = registry.manager.lock().unwrap();
        let add = json!({"root": project.path()});
        manager.mutate(Method::POST, "/projects", add).unwrap();

        manager.data.default_id.clone()
    };

    // Queue the read behind a controlled job, then drop its waiter before
    // the worker can run. Closing the channel also unblocks on panic.
    let (release, wait) = mpsc::channel::<()>();
    let blocker = spawn_blocking(move || wait.recv());

    tokio::select! {
        biased;
        result = registry.citation(None, "source", 1) => panic!("unexpected result {result:?}"),
        _ = std::future::ready(()) => {}
    }

    {
        let mut manager = registry.manager.try_lock().unwrap();
        manager.retire_router(&id);

        assert!(manager.active[&id].busy());
        assert_eq!(manager.delete(0, "index").unwrap_err().status(), 409);
    }

    drop(release);
    let _ = blocker.await.unwrap();
    spawn_blocking(|| ()).await.unwrap();

    let manager = registry.manager.try_lock().unwrap();
    assert!(!manager.active[&id].busy());
}
