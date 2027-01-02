//! Read-only access to the same manager used by the search API.
use super::{routes::route, Manager, PROJECT_NOT_FOUND};
use crate::workspace::{citation_roots, citations};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::Router;
use serde_json::{json, Value};
use std::io;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct ProjectRegistry {
    pub(super) manager: Arc<Mutex<Manager>>,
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

    /// Delegate on contention, keeping a missing selection distinct from a busy registry.
    fn selected_id(&self, selected: Option<&str>) -> Option<Option<String>> {
        let manager = self.manager.try_lock().ok()?;
        let key = selected.unwrap_or(&manager.data.default_id);

        Some(
            manager
                .data
                .projects
                .iter()
                .find(|project| project.id == key)
                .map(|project| project.id.clone()),
        )
    }

    pub fn contains_project(&self, selected: Option<&str>) -> bool {
        self.selected_id(selected).flatten().is_some()
    }

    /// Returns the selected project's repository root paths without starting indexing.
    pub fn project_roots(&self, selected: Option<&str>) -> Vec<PathBuf> {
        let Ok(manager) = self.manager.try_lock() else {
            return Vec::new();
        };

        let key = selected.unwrap_or(&manager.data.default_id);
        manager
            .data
            .projects
            .iter()
            .find(|project| project.id == key)
            .map(|project| project.roots.iter().map(|repo| repo.root.clone()).collect())
            .unwrap_or_default()
    }

    /// Read a cited source without starting the project index.
    pub async fn citation(
        &self,
        selected: Option<&str>,
        path: &str,
        line: usize,
    ) -> io::Result<Option<Value>> {
        let (roots, lease) = {
            let mut manager = self
                .manager
                .try_lock()
                .map_err(|_| io::ErrorKind::WouldBlock)?;
            let key = selected.unwrap_or(&manager.data.default_id);
            let project = manager.project(key).map_err(|_| io::ErrorKind::NotFound)?;
            let roots = project.roots.clone();
            let id = project.id.clone();

            (roots, manager.active.entry(id).or_default().lease())
        };

        let path = path.to_owned();
        let cancel = CancellationToken::new();
        let _guard = cancel.clone().drop_guard();

        tokio::task::spawn_blocking(move || {
            let _lease = lease;
            let roots = citation_roots(roots, &cancel)?;

            citations::from_repos(&roots, &path, line, &cancel)
        })
        .await
        .map_err(io::Error::other)?
    }

    /// Use the registry's validated identity to construct the internal route.
    /// The selection header is never used as a URI or filesystem path.
    pub async fn health(&self, selected: Option<&str>) -> Option<Response> {
        let Some(id) = self.selected_id(selected)? else {
            return Some(PROJECT_NOT_FOUND.into_response());
        };

        let request = Request::get(format!("/projects/{id}/health"))
            .body(Body::empty())
            .ok()?;

        Some(
            route(State(self.manager.clone()), request)
                .await
                .into_response(),
        )
    }
}

#[cfg(test)]
mod tests;
