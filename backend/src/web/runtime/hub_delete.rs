//! Project deletion coordination and active-request guard tracking for `RuntimeHub`.
use super::http_util::{api_error, json_status};
use super::hub::RuntimeHub;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex as StdMutex};
use tower::ServiceExt;

pub(crate) struct ProjectRequestGuard {
    project_id: String,
    active: Arc<StdMutex<HashMap<String, usize>>>,
}

impl Drop for ProjectRequestGuard {
    fn drop(&mut self) {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(count) = active.get_mut(&self.project_id) {
            if *count <= 1 {
                active.remove(&self.project_id);
            } else {
                *count -= 1;
            }
        }
    }
}

struct DeleteGuard {
    project_id: String,
    deleting: Arc<StdMutex<HashSet<String>>>,
}

impl Drop for DeleteGuard {
    fn drop(&mut self) {
        self.deleting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.project_id);
    }
}

impl RuntimeHub {
    /// Tracks an in-flight project request; returns `None` if deletion is in progress.
    pub(crate) fn track_project_request(&self, project_id: &str) -> Option<ProjectRequestGuard> {
        let deleting = self.deleting.lock().unwrap_or_else(|e| e.into_inner());
        if deleting.contains(project_id) {
            return None;
        }

        let mut active = self
            .active_requests
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        *active.entry(project_id.to_owned()).or_insert(0) += 1;

        Some(ProjectRequestGuard {
            project_id: project_id.to_owned(),
            active: Arc::clone(&self.active_requests),
        })
    }

    /// Coordinates project deletion across active requests, schedules, runs, and daemon registry.
    pub(crate) async fn delete_project(&self, id: &str, mode: &str) -> Response {
        if !matches!(mode, "index" | "all") {
            return json_status(
                StatusCode::BAD_REQUEST,
                json!({ "message": "Choose deletion mode: index or all." }),
            );
        }

        if self.resolve_project_id(Some(id)).await.is_none() {
            return json_status(
                StatusCode::NOT_FOUND,
                json!({ "message": "Project no longer exists. Refresh projects and try again." }),
            );
        }

        let _delete_guard = {
            let mut deleting = self.deleting.lock().unwrap_or_else(|e| e.into_inner());
            let active = self
                .active_requests
                .lock()
                .unwrap_or_else(|e| e.into_inner());

            if deleting.contains(id) || active.get(id).copied().unwrap_or(0) > 0 {
                return json_status(
                    StatusCode::CONFLICT,
                    json!({ "message": "Project is busy. Try again after active requests finish." }),
                );
            }

            deleting.insert(id.to_owned());
            DeleteGuard {
                project_id: id.to_owned(),
                deleting: Arc::clone(&self.deleting),
            }
        };

        let existing = {
            let map = self.projects.lock().await;
            map.get(id).cloned()
        };

        if let Some(ctx) = existing {
            if ctx.runs.busy() || ctx.gate.busy() || ctx.scheduler.background().busy() {
                return json_status(
                    StatusCode::CONFLICT,
                    json!({ "message": "Project is busy. Try again after active requests finish." }),
                );
            }

            self.projects.lock().await.remove(id);
            ctx.scheduler.close().await;
            ctx.runs.close().await;
            if let Some(worker) = &ctx.learning_worker {
                worker.shutdown().await;
            }
            ctx.knowledge.cancel_study();
            self.browsers.close_project(id).await;
        }

        let payload = serde_json::to_vec(&json!({ "mode": mode })).unwrap_or_default();
        let Ok(req) = Request::builder()
            .method("DELETE")
            .uri(format!("/projects/{id}"))
            .header("content-type", "application/json")
            .body(Body::from(payload))
        else {
            return api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "delete_failed",
                "Could not build delete request.",
            );
        };

        let Ok(resp) = self.daemon_app.clone().oneshot(req).await;

        let status = resp.status();
        let bytes = to_bytes(resp.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap_or_default();
        let mut body: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}));

        if status.is_success() {
            self.enrich_catalog(&mut body);
        }

        json_status(status, body)
    }
}
