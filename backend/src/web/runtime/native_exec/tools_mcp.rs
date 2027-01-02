//! MCP configuration loading, env expansion, catalog publishing, and pool syncing.

use std::collections::BTreeMap;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use codeberg_agent::context::ContextStore;
use codeberg_agent::prompts::{McpPromptServer, McpPromptTool};
use codeberg_agent::tools::mcp_bridge::McpBridge;
use codeberg_agent::ToolRegistry;
use codeberg_mcp::{mcp_config_from_env, McpConfigIo, McpPool, McpServerStatus, NamespacedMcpTool};
use serde_json::json;
use sha2::{Digest, Sha256};

pub(crate) struct McpSyncInput<'a> {
    pub pool: &'a Arc<McpPool>,
    pub bridge: &'a Arc<McpBridge>,
    pub context_store: Option<&'a Arc<ContextStore>>,
    pub home: &'a Path,
    pub user_home: &'a Path,
    pub project_id: &'a str,
    pub project_dir: &'a Path,
    pub project_roots: &'a [(String, PathBuf)],
}

/// Syncs configured MCP servers for `project_id`, writes schema catalogs, and registers tools.
pub(crate) async fn sync_and_register_mcp(
    input: McpSyncInput<'_>,
    registry: &mut ToolRegistry,
) -> (Vec<McpPromptServer>, bool) {
    let McpSyncInput {
        pool,
        bridge,
        context_store,
        home,
        user_home,
        project_id,
        project_dir,
        project_roots,
    } = input;

    let mut env_map: BTreeMap<String, String> = env::vars().collect();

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

    let prompt_servers = build_prompt_servers(bridge, project_id, context_store).await;
    (prompt_servers, true)
}

async fn build_prompt_servers(
    bridge: &Arc<McpBridge>,
    project_id: &str,
    context_store: Option<&Arc<ContextStore>>,
) -> Vec<McpPromptServer> {
    let reports = bridge.reports(project_id).await;
    let tools = bridge.catalog_listing(project_id).await;
    let mut grouped: BTreeMap<String, Vec<NamespacedMcpTool>> = BTreeMap::new();

    for entry in tools {
        grouped
            .entry(entry.descriptor.server.clone())
            .or_default()
            .push(entry);
    }

    let mut servers = Vec::with_capacity(reports.len());

    for report in reports {
        let server_entries = grouped.remove(&report.name).unwrap_or_default();
        let catalog_dir = match context_store {
            Some(store) => {
                write_server_catalog(store, &report.name, &report.status, &server_entries).await
            }
            None => None,
        };

        let server_tools = server_entries
            .into_iter()
            .map(|entry| McpPromptTool {
                name: entry.descriptor.name,
                callable: entry.namespaced_name,
            })
            .collect();

        servers.push(McpPromptServer {
            name: report.name,
            status: report.status,
            tools: server_tools,
            catalog_dir,
        });
    }

    servers
}

async fn write_server_catalog(
    store: &ContextStore,
    server_name: &str,
    status: &McpServerStatus,
    entries: &[NamespacedMcpTool],
) -> Option<String> {
    let folder = catalog_folder(server_name);

    match status {
        McpServerStatus::Unavailable { error } => {
            let rel = format!("mcp/{folder}/STATUS.txt");
            let body = format!("state: unavailable\nerror: {error}\n");
            let written = store.write_rel(&rel, &body).await.ok()?;
            written.parent().map(|p| p.to_string_lossy().into_owned())
        }
        McpServerStatus::Connected { .. } => {
            let mut listing = vec!["state: connected".to_owned()];

            for entry in entries {
                listing.push(format!(
                    "{}\t{}",
                    entry.descriptor.name, entry.namespaced_name
                ));
            }

            listing.push(String::new());
            let tools_rel = format!("mcp/{folder}/TOOLS.txt");
            let tools_path = store
                .write_rel(&tools_rel, &listing.join("\n"))
                .await
                .ok()?;
            let _ = store
                .write_rel(&format!("mcp/{folder}/STATUS.txt"), "state: connected\n")
                .await;

            for entry in entries {
                let doc = json!({
                    "server": server_name,
                    "tool": entry.descriptor.name,
                    "callable": entry.namespaced_name,
                    "description": entry.descriptor.description.as_deref().unwrap_or(""),
                    "inputSchema": entry.descriptor.input_schema,
                });

                if let Ok(pretty) = serde_json::to_string_pretty(&doc) {
                    let file_stem = safe_segment(&entry.descriptor.name);
                    let rel = format!("mcp/{folder}/{file_stem}.json");
                    let _ = store.write_rel(&rel, &format!("{pretty}\n")).await;
                }
            }

            tools_path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
        }
        McpServerStatus::Disabled | McpServerStatus::Closed => None,
    }
}

fn catalog_folder(server_name: &str) -> String {
    let digest = format!("{:x}", Sha256::digest(server_name.as_bytes()));
    let short = &digest[..8];
    format!("{}-{short}", safe_segment(server_name))
}

fn safe_segment(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('.');

    if trimmed.is_empty() {
        "item".to_owned()
    } else {
        trimmed.to_owned()
    }
}
