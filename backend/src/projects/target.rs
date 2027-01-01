//! Keep the selected project alive through routing and blocking tool work.
use super::{Manager, Project, PROJECT_NOT_FOUND};
use crate::api::{build_backend, router_from_backend, Backend, Result};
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
    active: Arc<OnceCell<(Router, Arc<Backend>)>>,
    lease: ProjectLease,
}

impl Runtime {
    pub(super) fn initialized(router: Router, backend: Arc<Backend>) -> Self {
        Self {
            active: Arc::new(OnceCell::new_with(Some((router, backend)))),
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
        self.active = Arc::default();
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
    pub(super) fn lease(&self) -> ProjectLease {
        self.runtime.lease()
    }

    pub(super) async fn active(&self) -> Result<&(Router, Arc<Backend>)> {
        self.runtime
            .active
            .get_or_try_init(|| async {
                let lease = self.runtime.lease();
                let roots = self.project.roots.clone();
                let worker = self.worker.clone();
                let parsed_path = self.parsed_path.clone();

                tokio::task::spawn_blocking(move || {
                    let _lease = lease;
                    let config = roots
                        .iter()
                        .map(|repo| format!("{}\t{}", repo.key, repo.root.display()))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let backend = build_backend(&config, worker, Some(parsed_path))?;
                    let router = router_from_backend(Arc::clone(&backend));

                    Ok::<_, io::Error>((router, backend))
                })
                .await
                .map_err(io::Error::other)?
            })
            .await
            .map_err(Into::into)
    }

    pub(super) async fn forward(self, mut request: Request) -> Result<Response> {
        let (router, _) = self.active().await?;

        request.extensions_mut().insert(self.runtime.lease());

        Ok(router.clone().oneshot(request).await.unwrap())
    }
}
