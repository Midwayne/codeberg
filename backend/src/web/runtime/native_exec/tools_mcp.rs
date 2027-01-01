//! MCP configuration loading, connection pool syncing, and prompt server summary assembly.

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use codeberg_agent::prompts::{McpPromptServer, McpPromptTool};
use codeberg_agent::tools::mcp_bridge::McpBridge;
use codeberg_agent::ToolRegistry;
use codeberg_mcp::{mcp_config_from_env, McpConfigIo, McpPool};

const MCP_ENV_KEYS: [&str; 5] = [
    "CODEBERG_MCP_USE",
    "CODEBERG_MCP_CONFIG",
    "CODEBERG_DBMCP_USE",
    "CODEBERG_DBMCP_SPEC",
    "CODEBERG_DBMCP_BIN",
];

pub(crate) struct McpSyncInput<'a> {
    pub pool: &'a Arc<McpPool>,
    pub bridge: &'a Arc<McpBridge>,
    pub home: &'a Path,
    pub user_home: &'a Path,
    pub project_id: &'a str,
    pub project_dir: &'a Path,
    pub project_roots: &'a [(String, PathBuf)],
}

/// Syncs configured MCP servers for `project_id` and registers their tools into `registry`.
pub(crate) async fn sync_and_register_mcp(
    input: McpSyncInput<'_>,
    registry: &mut ToolRegistry,
) -> (Vec<McpPromptServer>, bool) {
    let McpSyncInput {
        pool,
        bridge,
        home,
        user_home,
        project_id,
        project_dir,
        project_roots,
    } = input;

    let mut env_map = BTreeMap::new();

    for key in MCP_ENV_KEYS {
        if let Ok(value) = env::var(key) {
            if !value.is_empty() {
                env_map.insert(key.to_owned(), value);
            }
        }
    }

    env_map.insert(
        "CODEBERG_HOME".to_owned(),
        home.to_string_lossy().into_owned(),
    );
    env_map.insert(
        "CODEBERG_PROJECT_HOME".to_owned(),
        project_dir.to_string_lossy().into_owned(),
    );

    if !project_roots.is_empty() {
        let roots_tsv = project_roots
            .iter()
            .map(|(key, path)| format!("{key}\t{}", path.display()))
            .collect::<Vec<_>>()
            .join("\n");
        env_map.insert("CODEBERG_ROOTS".to_owned(), roots_tsv);
    }

    let cwd = project_roots
        .first()
        .map(|(_, path)| path.as_path())
        .unwrap_or(project_dir);

    let config = {
        let io = McpConfigIo::default();
        mcp_config_from_env(&env_map, cwd, user_home, &io)
    };

    if !config.enabled || config.servers.is_empty() {
        if !pool.reports(project_id).await.is_empty() {
            pool.shutdown_project(project_id).await;
            bridge.reset_project(project_id);
        }

        return (Vec::new(), false);
    }

    let _reports = pool.sync_project(project_id, &config).await;
    bridge.register_into(project_id, registry).await;

    let prompt_servers = build_prompt_servers(bridge, project_id).await;
    (prompt_servers, true)
}

async fn build_prompt_servers(bridge: &Arc<McpBridge>, project_id: &str) -> Vec<McpPromptServer> {
    let reports = bridge.reports(project_id).await;
    let tools = bridge.catalog_listing(project_id).await;
    let mut grouped: BTreeMap<String, Vec<McpPromptTool>> = BTreeMap::new();

    for entry in tools {
        grouped
            .entry(entry.descriptor.server.clone())
            .or_default()
            .push(McpPromptTool {
                name: entry.descriptor.name.clone(),
                callable: entry.namespaced_name,
            });
    }

    reports
        .into_iter()
        .map(|report| {
            let server_tools = grouped.remove(&report.name).unwrap_or_default();
            McpPromptServer {
                name: report.name,
                status: report.status,
                tools: server_tools,
                catalog_dir: None,
            }
        })
        .collect()
}
