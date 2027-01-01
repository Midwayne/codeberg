//! Per-turn native `ToolRegistry` assembly holding the scoped `InProcessBackend` lease.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use codeberg_agent::context::ContextStore;
use codeberg_agent::decisions::{
    decision_tools, DecisionCatalog, DecisionRouter, LocalRootFileReader,
};
use codeberg_agent::prompts::McpPromptServer;
use codeberg_agent::subagents::{
    subagent_max_steps_from_env, subagent_tools, LlmSubagentDriver, SubagentConfig, SubagentRuntime,
};
use codeberg_agent::tools::canvas::CanvasStore;
use codeberg_agent::tools::codebase::{build_codebase_tools, CodebaseToolOptions};
use codeberg_agent::tools::mcp_bridge::McpBridge;
use codeberg_agent::tools::script::{ScriptConfig, ScriptMcpProvider, ScriptTool};
use codeberg_agent::tools::web::WebConfig;
use codeberg_agent::worklist::WorklistStore;
use codeberg_agent::{CodeSearchBackend, ToolRegistry};
use codeberg_d::settings_file::read as read_settings_file;
use codeberg_d::tool_settings::Preferences;
use codeberg_d::{InProcessBackend, ProjectRegistry};
use codeberg_llm::{GenaiProvider, LlmProvider};
use codeberg_mcp::McpPool;
use serde_json::Value;

use super::provider::{has_env, ResolvedModel};
use super::tools_canvas_web::{register_canvas_tools, register_web_tools};
use super::tools_local::{register_context_tools, register_worklist_tools};
use super::tools_mcp::{sync_and_register_mcp, McpSyncInput};

/// Per-turn bundle retaining the `InProcessBackend` lease strictly for this turn's lifetime.
pub(crate) struct TurnTools {
    pub registry: ToolRegistry,
    pub context_store: Option<Arc<ContextStore>>,
    pub mcp_servers: Vec<McpPromptServer>,
    pub web_enabled: bool,
    pub web_search_enabled: bool,
    pub has_vectors: bool,
    pub has_decisions: bool,
    pub backend: Option<InProcessBackend>,
}

pub(crate) struct TurnToolInputs<'a> {
    pub home: &'a Path,
    pub user_home: &'a Path,
    pub project_id: &'a str,
    pub project_dir: &'a Path,
    pub sessions_dir: &'a Path,
    pub chat_id: &'a str,
    pub daemon_url: &'a str,
    pub registry: &'a ProjectRegistry,
    pub mcp_pool: &'a Arc<McpPool>,
    pub mcp_bridge: &'a Arc<McpBridge>,
    pub shared_genai: &'a Arc<GenaiProvider>,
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

    if let Ok(worklist_store) = WorklistStore::for_session(input.sessions_dir, input.chat_id) {
        register_worklist_tools(&mut tools, Arc::new(worklist_store));
    }

    let canvas_url = format!(
        "{}/api/settings/canvas",
        input.daemon_url.trim_end_matches('/')
    );
    let canvas_store = Arc::new(CanvasStore::new(
        input.project_dir.join("canvas"),
        canvas_url,
        false,
    ));
    register_canvas_tools(&mut tools, canvas_store, input.chat_id);

    let web_cfg = resolve_web_config(input.home);
    let (web_enabled, web_search_enabled) = register_web_tools(&mut tools, web_cfg);

    let (mcp_servers, mcp_active) = sync_and_register_mcp(
        McpSyncInput {
            pool: input.mcp_pool,
            bridge: input.mcp_bridge,
            home: input.home,
            user_home: input.user_home,
            project_id: input.project_id,
            project_dir: input.project_dir,
            project_roots: input.keyed_roots,
        },
        &mut tools,
    )
    .await;

    let has_decisions = register_decision_tool(
        &mut tools,
        input.resolved,
        input.shared_genai,
        input.keyed_roots,
    );

    let subagent_base = tools.clone();
    let subagent_cfg = SubagentConfig {
        max_steps: subagent_max_steps_from_env(|key| std::env::var(key).ok()),
        ..SubagentConfig::default()
    };
    let driver = Arc::new(
        LlmSubagentDriver::new(
            Arc::clone(&input.resolved.provider),
            input.resolved.target.clone(),
        )
        .with_reasoning_effort(input.resolved.reasoning_effort),
    );
    let subagent_rt = Arc::new(SubagentRuntime::new(subagent_cfg, driver, subagent_base));

    for tool in subagent_tools(subagent_rt) {
        tools.register(tool);
    }

    if let Some(script_cfg) = ScriptConfig::from_env() {
        let shared = Arc::new(RwLock::new(tools.clone()));
        let mut script_tool = ScriptTool::with_shared_registry(script_cfg, Arc::clone(&shared));

        if mcp_active {
            let mcp_provider = Arc::clone(input.mcp_bridge) as Arc<dyn ScriptMcpProvider>;
            script_tool = script_tool.with_mcp_provider(mcp_provider);
        }

        tools.register(Arc::new(script_tool));

        if let Ok(mut guard) = shared.write() {
            *guard = tools.clone();
        };
    }

    TurnTools {
        registry: tools,
        context_store,
        mcp_servers,
        web_enabled,
        web_search_enabled,
        has_vectors,
        has_decisions,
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
                    let path = root.get("path").and_then(Value::as_str)?;
                    Some((key.to_owned(), PathBuf::from(path)))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn resolve_web_config(home: &Path) -> WebConfig {
    let mut cfg = WebConfig::from_env();

    if let Ok(Some(bytes)) = read_settings_file(&home.join("tool-settings.json")) {
        if let Ok(text) = std::str::from_utf8(&bytes) {
            if let Ok(prefs) = Preferences::resolve(Some(text)) {
                let snap = prefs.snapshot(None);
                cfg.enabled =
                    cfg.enabled && snap.get("allowed").and_then(Value::as_bool).unwrap_or(true);

                if snap.get("webSearch").and_then(Value::as_bool) == Some(true) {
                    cfg.search_enabled = true;
                }
            }
        }
    }

    cfg
}

fn register_decision_tool(
    tools: &mut ToolRegistry,
    resolved: &ResolvedModel,
    shared_genai: &Arc<GenaiProvider>,
    keyed_roots: &[(String, PathBuf)],
) -> bool {
    let Some(reg) = &resolved.registry else {
        return false;
    };

    let catalog = DecisionCatalog::from_registry(reg, has_env);

    if catalog.models().is_empty() {
        return false;
    }

    let roots_map: BTreeMap<String, PathBuf> = keyed_roots.iter().cloned().collect();
    let provider = Arc::clone(shared_genai) as Arc<dyn LlmProvider>;
    let mut router = DecisionRouter::new(catalog, provider);

    if !roots_map.is_empty() {
        router = router.with_file_reader(Arc::new(LocalRootFileReader::new(roots_map)));
    }

    for tool in decision_tools(Arc::new(router)) {
        tools.register(tool);
    }

    true
}
