//! Lazy per-project runtime hub, pending schedule discovery, and graceful shutdown.
use super::config::StandaloneEnv;
use super::controls::{BrowserHub, StandaloneTools};
use super::hub_project::build_project_context;
use crate::web::update::BrowserUpdates;
use axum::body::{to_bytes, Body};
use axum::http::Request;
use axum::Router;
use codeberg_agent::tools::mcp_bridge::McpBridge;
use codeberg_d::local_views::canvas::CanvasService;
use codeberg_d::managed_search::SearchBridge;
use codeberg_d::run_manager::ProjectRuns;
use codeberg_d::schedules::{discover_pending_queues, ProjectScheduler};
use codeberg_d::session_store::{SessionError, SessionStore, WriteGate};
use codeberg_d::ProjectRegistry;
use codeberg_learning::knowledge::KnowledgeEngine;
use codeberg_learning::learning::{LearningRuntime, LearningWorker};
use codeberg_llm::GenaiProvider;
use codeberg_mcp::McpPool;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex as StdMutex};
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

/// Lazily initialized per-project state shared by all standalone HTTP handlers.
pub(crate) struct ProjectContext {
    pub project_id: String,
    pub project_dir: PathBuf,
    pub project_roots: Vec<PathBuf>,
    pub sessions_dir: PathBuf,
    pub learning_dir: PathBuf,
    pub home: PathBuf,
    pub env: StandaloneEnv,
    pub shared_genai: Arc<GenaiProvider>,
    pub store: SessionStore,
    pub gate: WriteGate,
    pub runs: Arc<ProjectRuns>,
    pub scheduler: Arc<ProjectScheduler>,
    pub canvas: CanvasService,
    pub learning: Arc<LearningRuntime>,
    pub knowledge: Arc<KnowledgeEngine>,
    pub learning_worker: Option<Arc<LearningWorker>>,
}

/// Top-level standalone runtime state managing lazy projects and native execution.
pub(crate) struct RuntimeHub {
    pub home: PathBuf,
    pub web_port: u16,
    pub registry: ProjectRegistry,
    pub daemon_app: Router,
    pub mcp_pool: Arc<McpPool>,
    pub mcp_bridge: Arc<McpBridge>,
    pub browsers: Arc<BrowserHub>,
    pub shared_genai: Arc<GenaiProvider>,
    pub env: StandaloneEnv,
    pub tools: StandaloneTools,
    pub(super) updates: Option<BrowserUpdates>,
    pub model_write_gate: Arc<AsyncMutex<()>>,
    pub failed_usage_writes: Arc<AtomicU64>,
    pub(super) projects: AsyncMutex<HashMap<String, Arc<ProjectContext>>>,
    pub(super) active_requests: Arc<StdMutex<HashMap<String, usize>>>,
    pub(super) deleting: Arc<StdMutex<HashSet<String>>>,
}

impl RuntimeHub {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        home: PathBuf,
        web_port: u16,
        registry: ProjectRegistry,
        daemon_app: Router,
        env: StandaloneEnv,
        search_bridge: Option<SearchBridge>,
        updates: Option<BrowserUpdates>,
    ) -> Arc<Self> {
        let browsers = Arc::new(BrowserHub::new());
        let tools = StandaloneTools::new(&home, search_bridge, Arc::clone(&browsers));
        let mcp_pool = Arc::new(McpPool::new());
        let mcp_bridge = Arc::new(
            McpBridge::new(Arc::clone(&mcp_pool), "")
                .with_trusted_servers(trusted_script_mcp_servers()),
        );
        let shared_genai = Arc::new(GenaiProvider::new());

        Arc::new(Self {
            home,
            web_port,
            registry,
            daemon_app,
            mcp_pool,
            mcp_bridge,
            browsers,
            shared_genai,
            env,
            tools,
            updates,
            model_write_gate: Arc::new(AsyncMutex::new(())),
            failed_usage_writes: Arc::new(AtomicU64::new(0)),
            projects: AsyncMutex::new(HashMap::new()),
            active_requests: Arc::new(StdMutex::new(HashMap::new())),
            deleting: Arc::new(StdMutex::new(HashSet::new())),
        })
    }

    /// Bounded startup scan: starts scheduler tick loops ONLY for projects with pending work.
    pub(crate) async fn start_pending_schedules(self: &Arc<Self>) {
        let home = self.home.clone();
        let Ok(Ok(discovery)) =
            tokio::task::spawn_blocking(move || discover_pending_queues(&home)).await
        else {
            return;
        };

        for project_id in discovery.pending {
            if let Ok(ctx) = self.project(&project_id).await {
                ctx.scheduler.start().await;
            }
        }
    }

    /// Lazily opens or returns the cached `ProjectContext`.
    pub(crate) async fn project(
        &self,
        project_id: &str,
    ) -> Result<Arc<ProjectContext>, SessionError> {
        let mut map = self.projects.lock().await;

        if let Some(existing) = map.get(project_id) {
            return Ok(Arc::clone(existing));
        }

        let ctx = build_project_context(self, project_id)?;
        map.insert(project_id.to_owned(), Arc::clone(&ctx));
        Ok(ctx)
    }

    /// Resolves a project ID from optional header selection against the catalog.
    pub(crate) async fn resolve_project_id(&self, selected: Option<&str>) -> Option<String> {
        let catalog = self.catalog_json().await?;
        let key = match selected {
            Some(id) => id,
            None => catalog["defaultId"].as_str().unwrap_or_default(),
        };

        if key.is_empty() {
            return None;
        }

        catalog["projects"]
            .as_array()?
            .iter()
            .find(|project| project["id"].as_str() == Some(key))
            .and_then(|project| project["id"].as_str())
            .map(str::to_owned)
    }

    /// Fetches the current catalog, falling back to the daemon router if the registry mutex is busy.
    pub(crate) async fn catalog_json(&self) -> Option<Value> {
        if let Some(view) = self.registry.browser_catalog() {
            return Some(view);
        }

        let req = Request::get("/projects").body(Body::empty()).ok()?;
        let resp = self.daemon_app.clone().oneshot(req).await.ok()?;

        if !resp.status().is_success() {
            return None;
        }

        let bytes = to_bytes(resp.into_body(), 2 * 1024 * 1024).await.ok()?;
        let mut view: Value = serde_json::from_slice(&bytes).ok()?;
        self.enrich_catalog(&mut view);
        Some(view)
    }

    pub(crate) fn enrich_catalog(&self, view: &mut Value) {
        let home = std::path::absolute(&self.home).unwrap_or_else(|_| self.home.clone());
        view["catalogPath"] = json!(home.join("projects.json"));

        if let Some(projects) = view.get_mut("projects").and_then(Value::as_array_mut) {
            for project in projects {
                self.enrich_project(project);
            }
        }
    }

    pub(crate) fn enrich_project(&self, project: &mut Value) {
        let home = std::path::absolute(&self.home).unwrap_or_else(|_| self.home.clone());

        if let Some(id) = project.get("id").and_then(Value::as_str).map(str::to_owned) {
            project["configDirectory"] = json!(home.join("projects").join(id));
        }
    }

    /// Gracefully closes schedulers, run managers, learning workers, browsers, and MCP pools.
    pub(crate) async fn shutdown(&self) {
        let contexts: Vec<Arc<ProjectContext>> = {
            let mut map = self.projects.lock().await;
            map.drain().map(|(_, ctx)| ctx).collect()
        };

        for ctx in &contexts {
            ctx.scheduler.close().await;
        }

        for ctx in &contexts {
            ctx.runs.close().await;
        }

        for ctx in &contexts {
            if let Some(worker) = &ctx.learning_worker {
                worker.shutdown().await;
            }
            ctx.knowledge.cancel_study();
        }

        self.browsers.shutdown_all().await;
        self.mcp_pool.shutdown_all().await;
    }
}

fn trusted_script_mcp_servers() -> Vec<String> {
    std::env::var("CODEBERG_SCRIPT_MCP")
        .ok()
        .map(|raw| {
            raw.split([',', ' ', '\t', '\n'])
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
