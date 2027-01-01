//! Keep the selected project alive through routing and blocking tool work.
use super::{Manager, Project, PROJECT_NOT_FOUND};
use crate::api::{build_router, Result};
use crate::WorkerConfig;
use axum::Router;
use axum::{extract::Request, response::Response};
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::OnceCell;
use tower::ServiceExt;

/// A project keeps one lease identity across all router generations.
#[derive(Clone, Default)]
pub(crate) struct ProjectLease(Arc<()>);

#[derive(Clone, Default)]
pub(super) struct Runtime {
    router: Arc<OnceCell<Router>>,
    lease: ProjectLease,
}

impl Runtime {
    pub(super) fn initialized(router: Router) -> Self {
        Self {
            router: Arc::new(OnceCell::new_with(Some(router))),
            lease: ProjectLease::default(),
        }
    }

    pub(super) fn lease(&self) -> ProjectLease {
        self.lease.clone()
    }

    pub(super) fn busy(&self) -> bool {
        Arc::strong_count(&self.lease.0) > 1
    }

    pub(super) fn retire(&mut self) {
        self.router = Arc::default();
    }
}

pub(super) struct Target {
    runtime: Runtime,
    project: Project,
    worker: Option<WorkerConfig>,
    parsed_path: PathBuf,
}

impl Manager {
    pub(super) fn project(&self, key: &str) -> Result<&Project> {
        self.data
            .projects
            .iter()
            .find(|project| project.id == key)
            .ok_or(PROJECT_NOT_FOUND)
    }

    pub(super) fn target(&mut self, project: Project) -> Target {
        let runtime = self.active.entry(project.id.clone()).or_default().clone();
        let mut worker = self.worker.clone();
        let configured = self.startup_id.as_ref() == Some(&project.id);

        // A launch-configured project keeps the cache it started with, so a
        // retry does not move it and force every chunk to be embedded again.
        if let Some(config) = worker.as_mut().filter(|_| !configured) {
            config.cache = Some(self.project_dir(&project.id).join("rust-index"));
        }

        Target {
            runtime,
            worker,
            parsed_path: self.parsed_path(&project.id),
            project,
        }
    }
}

impl Target {
    pub(super) async fn forward(self, mut request: Request) -> Result<Response> {
        let router = self
            .runtime
            .router
            .get_or_try_init(|| async {
                let lease = self.runtime.lease();
                tokio::task::spawn_blocking(move || {
                    let _lease = lease;
                    let config = self
                        .project
                        .roots
                        .iter()
                        .map(|repo| format!("{}\t{}", repo.key, repo.root.display()))
                        .collect::<Vec<_>>()
                        .join("\n");

                    build_router(&config, self.worker, Some(self.parsed_path))
                })
                .await
                .map_err(io::Error::other)?
            })
            .await?;

        request.extensions_mut().insert(self.runtime.lease());

        Ok(router.clone().oneshot(request).await.unwrap())
    }
}
