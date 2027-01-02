//! Per-turn native `ToolRegistry` assembly holding the scoped `InProcessBackend` lease.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use codeberg_agent::context::{publish_skills, ContextStore};
use codeberg_agent::decisions::{
    decision_tools, DecisionCatalog, DecisionRouter, LocalRootFileReader,
};
use codeberg_agent::prompts::{McpPromptServer, SkillSummary};
use codeberg_agent::subagents::{
    subagent_max_steps_from_env, subagent_tools, LlmSubagentDriver, StepDriver, SubagentConfig,
    SubagentRuntime,
};
use codeberg_agent::tools::canvas::CanvasStore;
use codeberg_agent::tools::codebase::{build_codebase_tools, BatchTool, CodebaseToolOptions};
use codeberg_agent::tools::mcp_bridge::McpBridge;
use codeberg_agent::tools::script::{ScriptConfig, ScriptMcpProvider, ScriptTool};
use codeberg_agent::tools::web::WebConfig;
use codeberg_agent::worklist::WorklistStore;
use codeberg_agent::{CodeSearchBackend, ToolRegistry};
use codeberg_d::local_views::extensions::{discover_skill_paths, ExtensionsQuery};
use codeberg_d::schedules::ProjectScheduler;
use codeberg_d::{InProcessBackend, ProjectRegistry};
use codeberg_learning::knowledge::KnowledgeEngine;
use codeberg_learning::learning::LearningRuntime;
use codeberg_learning::LearningSettings;
use codeberg_llm::{GenaiProvider, LlmProvider};
use codeberg_mcp::McpPool;
use serde_json::Value;

use super::provider::{resolve_choice_model, resolve_role_model, ModelRole, ResolvedModel};
use super::tools_canvas_web::{register_canvas_tools, register_web_tools};
use super::tools_extra::{register_knowledge_tool, register_schedule_tools};
use super::tools_local::{register_context_tools, register_worklist_tools};
use super::tools_mcp::{sync_and_register_mcp, McpSyncInput};
use super::tools_subagents::{
    merged_env, register_browser_tools, DefaultModelDecisionTool, UsageLedgerDecisionSink,
    UsageRecordingSubagentDriver,
};
use crate::web::runtime::config::StandaloneEnv;
use crate::web::runtime::controls::BrowserHub;
use crate::web::runtime::models_yaml::has_env;

/// Per-turn bundle retaining the `InProcessBackend` lease strictly for this turn's lifetime.
pub(crate) struct TurnTools {
    pub registry: ToolRegistry,
    pub context_store: Option<Arc<ContextStore>>,
    pub mcp_servers: Vec<McpPromptServer>,
    pub mcp_active: bool,
    pub skills: Vec<SkillSummary>,
    pub web_enabled: bool,
    pub web_search_enabled: bool,
    pub has_vectors: bool,
    pub has_decisions: bool,
    pub has_batch: bool,
    pub backend: Option<InProcessBackend>,
}

pub(crate) struct TurnToolInputs<'a> {
    pub home: &'a Path,
    pub env_cfg: &'a StandaloneEnv,
    pub project_id: &'a str,
    pub project_dir: &'a Path,
    pub sessions_dir: &'a Path,
    pub chat_id: &'a str,
    pub run_id: &'a str,
    pub web_canvas_url: &'a str,
    pub diagrams: bool,
    pub selection: Option<&'a Value>,
    pub tools_env: &'a BTreeMap<&'static str, String>,
    pub registry: &'a ProjectRegistry,
    pub learning: &'a Arc<LearningRuntime>,
    pub knowledge: &'a Arc<KnowledgeEngine>,
    pub scheduler: Option<Arc<ProjectScheduler>>,
    pub browsers: &'a Arc<BrowserHub>,
    pub mcp_pool: &'a Arc<McpPool>,
    pub mcp_bridge: &'a Arc<McpBridge>,
    pub shared_genai: &'a Arc<GenaiProvider>,
    pub failed_usage_writes: &'a Arc<AtomicU64>,
    pub resolved: &'a ResolvedModel,
    pub keyed_roots: &'a [(String, PathBuf)],
}

/// Assembles all enabled native tools for a single turn with zero loopback HTTP.
pub(crate) async fn build_turn_tools(input: TurnToolInputs<'_>) -> TurnTools {
    let mut tools = ToolRegistry::new();
    let mut has_vectors = false;
    let backend = input
        .registry
        .code_search_backend(Some(input.project_id))
        .await
        .ok();

    if let Some(ref in_proc) = backend {
        let search_backend: Arc<dyn CodeSearchBackend> = Arc::new(in_proc.clone());

        if let Ok(catalog) = search_backend.list_tools().await {
            has_vectors = catalog
                .tools
                .iter()
                .any(|spec| matches!(spec.name.as_str(), "hybrid_search" | "search"));
        }

        if let Ok(codebase_tools) =
            build_codebase_tools(search_backend, CodebaseToolOptions::default()).await
        {
            for tool in codebase_tools {
                tools.register(tool);
            }
        }
    }

    let context_store = ContextStore::open(input.project_dir.join(".context"))
        .ok()
        .map(Arc::new);

    if let Some(ref cs) = context_store {
        register_context_tools(&mut tools, Arc::clone(cs));
    }

    let skills = discover_and_publish_skills(
        input.home,
        &input.env_cfg.user_home,
        input.project_dir,
        input.keyed_roots,
        context_store.as_deref(),
    )
    .await;

    if let Ok(worklist_store) = WorklistStore::for_session(input.sessions_dir, input.chat_id) {
        register_worklist_tools(&mut tools, Arc::new(worklist_store));
    }

    if input.diagrams {
        let canvas_store = Arc::new(CanvasStore::new(
            input.project_dir.join("canvas"),
            input.web_canvas_url.to_owned(),
            false,
        ));

        if canvas_store.available() {
            register_canvas_tools(&mut tools, canvas_store, input.chat_id);
        }
    }

    let web_cfg = WebConfig::from_lookup(|key| merged_env(input.tools_env, key));
    let (web_enabled, web_search_enabled) = register_web_tools(&mut tools, web_cfg);

    register_browser_tools(
        &mut tools,
        input.browsers,
        input.home,
        input.project_id,
        input.chat_id,
        input.resolved,
        input.tools_env,
        input.failed_usage_writes,
    );

    if should_register_knowledge_tool(input.learning) {
        register_knowledge_tool(
            &mut tools,
            Arc::clone(input.knowledge),
            Arc::clone(input.learning),
        );
    }

    if let Some(ref scheduler) = input.scheduler {
        register_schedule_tools(
            &mut tools,
            Arc::clone(scheduler),
            input.chat_id,
            input.run_id,
            input.selection.cloned(),
        );
    }

    let (mcp_servers, mcp_active) = sync_and_register_mcp(
        McpSyncInput {
            pool: input.mcp_pool,
            bridge: input.mcp_bridge,
            context_store: context_store.as_ref(),
            home: input.home,
            user_home: &input.env_cfg.user_home,
            project_id: input.project_id,
            project_dir: input.project_dir,
            project_roots: input.keyed_roots,
        },
        &mut tools,
    )
    .await;

    let has_decisions = register_decision_tool(&mut tools, &input);

    let batch_allowed = input
        .resolved
        .overrides
        .as_ref()
        .and_then(|ov| ov.tool_batch)
        .unwrap_or(true);
    let has_batch = if batch_allowed {
        let batch_tool = BatchTool::new(tools.clone());
        tools.register(Arc::new(batch_tool));
        true
    } else {
        false
    };

    register_subagents(&mut tools, &input);

    if let Some(script_cfg) = ScriptConfig::from_env() {
        let mut script_tool = ScriptTool::new(script_cfg, tools.clone());

        if mcp_active {
            let mcp_provider = Arc::clone(input.mcp_bridge) as Arc<dyn ScriptMcpProvider>;
            script_tool = script_tool.with_mcp_provider(mcp_provider);
        }

        tools.register(Arc::new(script_tool));
    }

    TurnTools {
        registry: tools,
        context_store,
        mcp_servers,
        mcp_active,
        skills,
        web_enabled,
        web_search_enabled,
        has_vectors,
        has_decisions,
        has_batch,
        backend,
    }
}

/// Extracts `(repo_key, path)` entries for `project_id` from `ProjectRegistry::browser_catalog`.
pub(crate) fn keyed_project_roots(
    registry: &ProjectRegistry,
    project_id: &str,
) -> Vec<(String, PathBuf)> {
    let Some(catalog) = registry.browser_catalog() else {
        return Vec::new();
    };

    let Some(projects) = catalog.get("projects").and_then(Value::as_array) else {
        return Vec::new();
    };

    let Some(project) = projects
        .iter()
        .find(|entry| entry.get("id").and_then(Value::as_str) == Some(project_id))
    else {
        return Vec::new();
    };

    project
        .get("roots")
        .and_then(Value::as_array)
        .map(|roots| {
            roots
                .iter()
                .filter_map(|root| {
                    let key = root.get("key").and_then(Value::as_str)?;
                    let path = root.get("root").and_then(Value::as_str)?;
                    Some((key.to_owned(), PathBuf::from(path)))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn any_knowledge_category_enabled(settings: &LearningSettings) -> bool {
    let cats = &settings.categories;
    cats.services || cats.flows || cats.concepts || cats.debugging || cats.procedures
}

fn should_register_knowledge_tool(learning: &LearningRuntime) -> bool {
    if !learning.env_enabled() {
        return false;
    }

    learning.settings().is_ok_and(|settings| {
        settings.enabled
            && settings.knowledge
            && settings.knowledge_recall
            && any_knowledge_category_enabled(&settings)
    })
}

async fn discover_and_publish_skills(
    home: &Path,
    user_home: &Path,
    project_dir: &Path,
    keyed_roots: &[(String, PathBuf)],
    context_store: Option<&ContextStore>,
) -> Vec<SkillSummary> {
    let query = ExtensionsQuery {
        user_home: user_home.to_path_buf(),
        codeberg_home: home.to_path_buf(),
        project_home: Some(project_dir.to_path_buf()),
        indexed_roots: keyed_roots.iter().map(|(_, p)| p.clone()).collect(),
        cwd: keyed_roots
            .first()
            .map(|(_, p)| p.clone())
            .unwrap_or_else(|| project_dir.to_path_buf()),
        env: BTreeMap::new(),
    };

    let discovered = tokio::task::spawn_blocking(move || discover_skill_paths(&query, false, None))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();

    let summaries: Vec<SkillSummary> = discovered
        .into_iter()
        .map(|(entry, path)| SkillSummary {
            name: entry.name,
            description: entry.description,
            file: path.to_string_lossy().into_owned(),
        })
        .collect();

    if let Some(store) = context_store {
        let _ = publish_skills(store, &summaries).await;
    }

    summaries
}

fn register_decision_tool(tools: &mut ToolRegistry, input: &TurnToolInputs<'_>) -> bool {
    let selected_key = match input.selection.and_then(|sel| sel.get("decisionModel")) {
        Some(Value::Null) => return false,
        Some(obj) => obj.get("key").and_then(Value::as_str).map(str::to_owned),
        None => None,
    };

    let Some(reg) = &input.resolved.registry else {
        return false;
    };

    let catalog = DecisionCatalog::from_registry(reg, has_env);

    if catalog.models().is_empty() {
        return false;
    }

    if let Some(ref key) = selected_key {
        if !catalog.models().iter().any(|entry| entry.key == *key) {
            return false;
        }
    }

    let roots_map: BTreeMap<String, PathBuf> = input.keyed_roots.iter().cloned().collect();
    let provider = Arc::clone(input.shared_genai) as Arc<dyn LlmProvider>;
    let sink = Arc::new(UsageLedgerDecisionSink {
        usage_dir: input.home.join("usage"),
        failed_usage_writes: Arc::clone(input.failed_usage_writes),
    });
    let mut router = DecisionRouter::new(catalog, provider).with_usage_sink(sink);

    if !roots_map.is_empty() {
        router = router.with_file_reader(Arc::new(LocalRootFileReader::new(roots_map)));
    }

    for tool in decision_tools(Arc::new(router)) {
        tools.register(Arc::new(DefaultModelDecisionTool {
            inner: tool,
            selected_key: selected_key.clone(),
        }));
    }

    true
}

fn register_subagents(tools: &mut ToolRegistry, input: &TurnToolInputs<'_>) {
    let subagents_sel = input.selection.and_then(|sel| sel.get("subagents"));

    if subagents_sel
        .and_then(|sub| sub.get("enabled"))
        .and_then(Value::as_bool)
        == Some(false)
    {
        return;
    }

    let custom_model = subagents_sel
        .and_then(|sub| sub.get("model"))
        .and_then(|choice| {
            resolve_choice_model(input.home, input.env_cfg, input.shared_genai, choice)
        })
        .or_else(|| {
            input
                .selection
                .and_then(|sel| sel.get("summary"))
                .and_then(|choice| {
                    resolve_choice_model(input.home, input.env_cfg, input.shared_genai, choice)
                })
        })
        .or_else(|| {
            resolve_role_model(
                input.home,
                input.env_cfg,
                input.shared_genai,
                ModelRole::Summary,
            )
        });

    let active = custom_model.as_ref().unwrap_or(input.resolved);
    let subagent_base = tools.clone();
    let subagent_cfg = SubagentConfig {
        max_steps: subagent_max_steps_from_env(|key| std::env::var(key).ok()),
        ..SubagentConfig::default()
    };
    let llm_driver = LlmSubagentDriver::new(Arc::clone(&active.provider), active.target.clone())
        .with_reasoning_effort(active.reasoning_effort);
    let driver: Arc<dyn StepDriver> = Arc::new(UsageRecordingSubagentDriver::new(
        llm_driver,
        input.home.join("usage"),
        active.model_key.clone(),
        active.model_spec.clone(),
        active.pricing.clone(),
        Arc::clone(input.failed_usage_writes),
    ));
    let subagent_rt = Arc::new(SubagentRuntime::new(subagent_cfg, driver, subagent_base));

    for tool in subagent_tools(subagent_rt) {
        tools.register(tool);
    }
}
