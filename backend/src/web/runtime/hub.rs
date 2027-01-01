//! Lazy per-project runtime hub, pending schedule discovery, and graceful shutdown.
use super::bridges::native_exec::{NativeCodebaseStudyRunner, NativeRunExecutor};
use super::bridges::{RunsScheduleDispatcher, StoreSessionHook, SupervisorRunExecutor};
use super::config::{ExecutionEngine, StandaloneEnv};
use super::controls::StandaloneTools;
use crate::web::update::BrowserUpdates;
use axum::body::{to_bytes, Body};
use axum::http::Request;
use axum::Router;
use codeberg_agent::tools::mcp_bridge::McpBridge;
use codeberg_d::execution::{ExecutionConfig, ExecutionSupervisor};
use codeberg_d::local_views::canvas::CanvasService;
use codeberg_d::managed_search::SearchBridge;
use codeberg_d::run_manager::{ProjectRuns, RunExecutor};
use codeberg_d::schedules::{discover_pending_queues, ProjectScheduler};
use codeberg_d::session_store::{SessionError, SessionStore, WriteGate};
use codeberg_d::ProjectRegistry;
use codeberg_learning::knowledge::{CodebaseStudyRunner, KnowledgeEngine};
use codeberg_learning::learning::LearningRuntime;
use codeberg_llm::GenaiProvider;
use codeberg_mcp::McpPool;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex as StdMutex, OnceLock, Weak};
use tokio::sync::Mutex as AsyncMutex;
use tower::ServiceExt;

/// Lazily initialized per-project state shared by all standalone HTTP handlers.
pub(crate) struct ProjectContext {
    pub project_id: String,
    pub project_dir: PathBuf,
    pub sessions_dir: PathBuf,
    pub learning_dir: PathBuf,
    pub store: SessionStore,
    pub gate: WriteGate,
    pub runs: Arc<ProjectRuns>,
    pub scheduler: Arc<ProjectScheduler>,
    pub canvas: CanvasService,
    pub learning: Arc<LearningRuntime>,
}

/// Top-level standalone runtime state managing lazy projects and execution engines.
pub(crate) struct RuntimeHub {
    pub home: PathBuf,
    pub daemon_url: String,
    pub registry: ProjectRegistry,
    pub daemon_app: Router,
    pub supervisor: ExecutionSupervisor,
    pub mcp_pool: Arc<McpPool>,
    pub mcp_bridge: Arc<McpBridge>,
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
        daemon_url: String,
        registry: ProjectRegistry,
        daemon_app: Router,
        env: StandaloneEnv,
        exec_config: ExecutionConfig,
        search_bridge: Option<SearchBridge>,
        updates: Option<BrowserUpdates>,
    ) -> Arc<Self> {
        let tools = StandaloneTools::new(&home, search_bridge);
        let supervisor = ExecutionSupervisor::new(exec_config);
        let mcp_pool = Arc::new(McpPool::new());
        let mcp_bridge = Arc::new(McpBridge::new(Arc::clone(&mcp_pool), ""));
        let shared_genai = Arc::new(GenaiProvider::new());

        Arc::new(Self {
            home,
            daemon_url,
            registry,
            daemon_app,
            supervisor,
            mcp_pool,
            mcp_bridge,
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

    /// Lazily opens or returns the cached `ProjectContext` without spawning Node.
    pub(crate) async fn project(
        &self,
        project_id: &str,
    ) -> Result<Arc<ProjectContext>, SessionError> {
        let mut map = self.projects.lock().await;
        if let Some(existing) = map.get(project_id) {
            return Ok(Arc::clone(existing));
        }

        let project_dir = self.home.join("projects").join(project_id);
        let sessions_dir = project_dir.join("web-sessions");
        let learning_dir = project_dir.join("learning");
        let canvas_dir = project_dir.join("canvas");

        let store = SessionStore::open_with_mode(&sessions_dir, self.env.store_mode)?;

        let runs_weak: Arc<OnceLock<Weak<ProjectRuns>>> = Arc::new(OnceLock::new());
        let gate_weak = Arc::clone(&runs_weak);
        let gate = WriteGate::with_searching(move || {
            gate_weak
                .get()
                .and_then(Weak::upgrade)
                .is_some_and(|runs| runs.busy())
        });

        let project_roots = self.registry.project_roots(Some(project_id));
        let study_runner: Option<Arc<dyn CodebaseStudyRunner>> = match self.env.execution_engine {
            ExecutionEngine::Native => Some(Arc::new(NativeCodebaseStudyRunner::new(
                project_id.to_owned(),
                self.home.clone(),
                self.env.clone(),
                self.registry.clone(),
                Arc::clone(&self.shared_genai),
                Arc::clone(&self.failed_usage_writes),
            ))),
            ExecutionEngine::Node => None,
        };
        let knowledge = Arc::new(KnowledgeEngine::new(
            learning_dir.clone(),
            project_roots,
            study_runner,
        ));
        let learning = Arc::new(
            LearningRuntime::new(learning_dir.clone()).with_knowledge_controller(knowledge),
        );

        let hook = Arc::new(StoreSessionHook::new(store.clone(), gate.clone()));
        let executor: Arc<dyn RunExecutor> = match self.env.execution_engine {
            ExecutionEngine::Native => Arc::new(NativeRunExecutor {
                project_id: project_id.to_owned(),
                project_dir: project_dir.clone(),
                sessions_dir: sessions_dir.clone(),
                learning_dir: learning_dir.clone(),
                home: self.home.clone(),
                daemon_url: self.daemon_url.clone(),
                env: self.env.clone(),
                registry: self.registry.clone(),
                store: store.clone(),
                learning: Arc::clone(&learning),
                mcp_pool: Arc::clone(&self.mcp_pool),
                mcp_bridge: Arc::clone(&self.mcp_bridge),
                shared_genai: Arc::clone(&self.shared_genai),
                failed_usage_writes: Arc::clone(&self.failed_usage_writes),
            }),
            ExecutionEngine::Node => Arc::new(SupervisorRunExecutor::new(
                project_id.to_owned(),
                self.home.clone(),
                self.daemon_url.clone(),
                self.supervisor.clone(),
                Arc::clone(&self.failed_usage_writes),
                self.env.execution_configured,
            )),
        };

        let runs = Arc::new(ProjectRuns::with_session_hook(
            sessions_dir.clone(),
            executor,
            hook,
        ));
        let _ = runs_weak.set(Arc::downgrade(&runs));

        let dispatcher = Arc::new(RunsScheduleDispatcher::new(
            Arc::clone(&runs),
            store.clone(),
        ));
        let sched_gate = gate.clone();
        let scheduler = Arc::new(
            ProjectScheduler::new(&sessions_dir, dispatcher).with_can_dispatch(Arc::new(
                move || !sched_gate.cleanup_active() && !sched_gate.resources_busy(),
            )),
        );

        let canvas = CanvasService::new(canvas_dir, false);

        let ctx = Arc::new(ProjectContext {
            project_id: project_id.to_owned(),
            project_dir,
            sessions_dir,
            learning_dir,
            store,
            gate,
            runs,
            scheduler,
            canvas,
            learning,
        });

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

    /// Gracefully closes schedulers, run managers, MCP pools, and any Node worker.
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

        self.mcp_pool.shutdown_all().await;
        let _ = self.supervisor.shutdown().await;
    }
}
