//! Per-project `ProjectContext` lazy initialization helpers for `RuntimeHub`.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock, Weak};

use codeberg_d::local_views::canvas::CanvasService;
use codeberg_d::run_manager::{ProjectRuns, RunExecutor};
use codeberg_d::schedules::ProjectScheduler;
use codeberg_d::session_store::{SessionError, SessionStore, WriteGate};
use codeberg_learning::knowledge::{CodebaseStudyRunner, KnowledgeEngine};
use codeberg_learning::learning::{
    FnModelResolver, LearningRuntime, LearningWorker, LearningWorkerConfig, WorkerModel,
    WorkerModelResolver,
};
use codeberg_learning::KnowledgeController;
use codeberg_llm::GenaiProvider;

use super::bridges::native_exec::provider::{resolve_role_model, ModelRole};
use super::bridges::native_exec::{NativeCodebaseStudyRunner, NativeRunExecutor};
use super::bridges::{RunsScheduleDispatcher, StoreSessionHook};
use super::config::StandaloneEnv;
use super::hub::{ProjectContext, RuntimeHub};
use super::titling::TitleRunnerConfig;

/// Builds a lazily initialized `ProjectContext` with Knowledge, LearningWorker, Runs, and Scheduler.
pub(super) fn build_project_context(
    hub: &RuntimeHub,
    project_id: &str,
) -> Result<Arc<ProjectContext>, SessionError> {
    let project_dir = hub.home.join("projects").join(project_id);
    let sessions_dir = project_dir.join("web-sessions");
    let learning_dir = project_dir.join("learning");
    let canvas_dir = project_dir.join("canvas");

    let store = SessionStore::open_with_mode(&sessions_dir, hub.env.store_mode)?;

    let runs_weak: Arc<OnceLock<Weak<ProjectRuns>>> = Arc::new(OnceLock::new());
    let gate_weak = Arc::clone(&runs_weak);
    let gate = WriteGate::with_searching(move || {
        gate_weak
            .get()
            .and_then(Weak::upgrade)
            .is_some_and(|runs| runs.busy())
    });

    let project_roots = hub.registry.project_roots(Some(project_id));
    let study_runner: Arc<dyn CodebaseStudyRunner> = Arc::new(NativeCodebaseStudyRunner::new(
        project_id.to_owned(),
        hub.home.clone(),
        hub.env.clone(),
        hub.registry.clone(),
        Arc::clone(&hub.shared_genai),
        Arc::clone(&hub.failed_usage_writes),
    ));

    let check_home = hub.home.clone();
    let check_env = hub.env.clone();
    let check_genai = Arc::clone(&hub.shared_genai);
    let knowledge = Arc::new(
        KnowledgeEngine::new(
            learning_dir.clone(),
            project_roots.clone(),
            Some(study_runner),
        )
        .with_learning_model_check(Arc::new(move || {
            resolve_role_model(&check_home, &check_env, &check_genai, ModelRole::Learning).is_some()
        })),
    );

    let mut learning_rt = LearningRuntime::new(learning_dir.clone())
        .with_knowledge_controller(Arc::clone(&knowledge) as Arc<dyn KnowledgeController>);

    if let Some(judge) =
        resolve_role_model(&hub.home, &hub.env, &hub.shared_genai, ModelRole::Judge)
    {
        learning_rt = learning_rt.with_judge_provider(judge.provider, judge.target);
    }

    let learning = Arc::new(learning_rt);

    let learning_worker = if learning.env_enabled() {
        let resolver = build_worker_model_resolver(
            hub.home.clone(),
            hub.env.clone(),
            Arc::clone(&hub.shared_genai),
        );
        Some(Arc::new(LearningWorker::start(
            Arc::clone(&learning),
            Arc::clone(&knowledge),
            resolver,
            project_roots.clone(),
            LearningWorkerConfig::default(),
        )))
    } else {
        None
    };

    let title_cfg = TitleRunnerConfig {
        home: hub.home.clone(),
        env: hub.env.clone(),
        shared_genai: Arc::clone(&hub.shared_genai),
        failed_usage_writes: Arc::clone(&hub.failed_usage_writes),
        project_id: project_id.to_owned(),
    };
    let hook = Arc::new(StoreSessionHook::new(
        store.clone(),
        gate.clone(),
        title_cfg,
    ));
    let scheduler_weak: Arc<OnceLock<Weak<ProjectScheduler>>> = Arc::new(OnceLock::new());
    let web_canvas_url = format!("http://127.0.0.1:{}/canvas", hub.web_port);

    let executor: Arc<dyn RunExecutor> = Arc::new(NativeRunExecutor {
        project_id: project_id.to_owned(),
        project_dir: project_dir.clone(),
        sessions_dir: sessions_dir.clone(),
        learning_dir: learning_dir.clone(),
        home: hub.home.clone(),
        web_canvas_url,
        env: hub.env.clone(),
        tools: hub.tools.clone(),
        browsers: Arc::clone(&hub.browsers),
        registry: hub.registry.clone(),
        store: store.clone(),
        learning: Arc::clone(&learning),
        knowledge: Arc::clone(&knowledge),
        scheduler: Arc::clone(&scheduler_weak),
        mcp_pool: Arc::clone(&hub.mcp_pool),
        mcp_bridge: Arc::clone(&hub.mcp_bridge),
        shared_genai: Arc::clone(&hub.shared_genai),
        failed_usage_writes: Arc::clone(&hub.failed_usage_writes),
    });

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
        ProjectScheduler::new(&sessions_dir, dispatcher).with_can_dispatch(Arc::new(move || {
            !sched_gate.cleanup_active() && !sched_gate.resources_busy()
        })),
    );
    let _ = scheduler_weak.set(Arc::downgrade(&scheduler));

    let canvas = CanvasService::new(canvas_dir, false);

    Ok(Arc::new(ProjectContext {
        project_id: project_id.to_owned(),
        project_dir,
        project_roots,
        sessions_dir,
        learning_dir,
        home: hub.home.clone(),
        env: hub.env.clone(),
        shared_genai: Arc::clone(&hub.shared_genai),
        store,
        gate,
        runs,
        scheduler,
        canvas,
        learning,
        knowledge,
        learning_worker,
    }))
}

fn build_worker_model_resolver(
    home: PathBuf,
    env: StandaloneEnv,
    shared_genai: Arc<GenaiProvider>,
) -> Arc<dyn WorkerModelResolver> {
    let l_home = home.clone();
    let l_env = env.clone();
    let l_genai = Arc::clone(&shared_genai);

    Arc::new(FnModelResolver::new(
        move || {
            resolve_role_model(&l_home, &l_env, &l_genai, ModelRole::Learning).map(|m| {
                WorkerModel {
                    provider: m.provider,
                    target: m.target,
                }
            })
        },
        move || {
            resolve_role_model(&home, &env, &shared_genai, ModelRole::Judge).map(|m| WorkerModel {
                provider: m.provider,
                target: m.target,
            })
        },
    ))
}
