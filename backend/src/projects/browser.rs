//! Read-only access to the same manager used by the search API.
use super::{routes::route, Manager};
use axum::Router;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};

#[derive(Clone)]
pub struct ProjectRegistry {
    manager: Arc<Mutex<Manager>>,
    generation: Arc<AtomicU64>,
}

impl ProjectRegistry {
    pub(super) fn attach(manager: Manager) -> (Router, Self) {
        let generation = manager.generation.clone();
        let manager = Arc::new(Mutex::new(manager));
        let api = Router::new().fallback(route).with_state(manager.clone());

        (
            api,
            Self {
                manager,
                generation,
            },
        )
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// If a mutation owns the manager, retain Node's bounded read and
    /// last-known-catalog behavior instead of blocking the browser listener.
    pub fn browser_catalog(&self) -> Option<Value> {
        let manager = self.manager.try_lock().ok()?;
        let home = std::path::absolute(&manager.home).ok()?;
        let mut view = manager.view();
        drop(manager);

        view["catalogPath"] = json!(home.join("projects.json"));
        for project in view["projects"].as_array_mut()? {
            let id = project["id"].as_str()?;
            project["configDirectory"] = json!(home.join("projects").join(id));
        }

        Some(view)
    }
}
