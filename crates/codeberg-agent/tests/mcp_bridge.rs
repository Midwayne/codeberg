use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use codeberg_agent::tools::mcp_bridge::{McpBridge, LOAD_MCP_TOOLS};
use codeberg_agent::tools::{ToolCallContext, ToolOutcome, ToolRegistry};
use codeberg_mcp::{
    compute_fingerprint, McpCallResult, McpConfig, McpConnection, McpConnector, McpError, McpPool,
    McpServerConfig, McpToolDescriptor, McpTransportConfig,
};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

struct FakeConnection {
    tools: Vec<McpToolDescriptor>,
    fail_with_error: bool,
    saw_cancel: Arc<Mutex<bool>>,
    calls: Arc<Mutex<Vec<(String, Value)>>>,
}

#[async_trait]
impl McpConnection for FakeConnection {
    async fn list_tools(&self) -> Result<Vec<McpToolDescriptor>, McpError> {
        Ok(self.tools.clone())
    }

    async fn call_tool(
        &self,
        tool: &str,
        args: Value,
        cancel: CancellationToken,
    ) -> Result<McpCallResult, McpError> {
        self.calls
            .lock()
            .unwrap()
            .push((tool.to_string(), args.clone()));

        if cancel.is_cancelled() {
            *self.saw_cancel.lock().unwrap() = true;
            return Err(McpError::Cancelled);
        }

        if self.fail_with_error {
            return Ok(McpCallResult {
                content: vec![json!({ "type": "text", "text": "remote boom" })],
                structured_content: None,
                is_error: true,
            });
        }

        Ok(McpCallResult {
            content: vec![json!({ "type": "text", "text": format!("called:{tool}") })],
            structured_content: Some(json!({ "args": args })),
            is_error: false,
        })
    }

    async fn close(&self) -> Result<(), McpError> {
        Ok(())
    }
}

struct FakeConnector {
    connections: BTreeMap<String, Arc<FakeConnection>>,
}

#[async_trait]
impl McpConnector for FakeConnector {
    async fn connect(&self, server: &McpServerConfig) -> Result<Arc<dyn McpConnection>, McpError> {
        match self.connections.get(&server.name) {
            Some(conn) => Ok(Arc::clone(conn) as Arc<dyn McpConnection>),
            None => Err(McpError::Transport("connection refused".to_string())),
        }
    }
}

fn server_cfg(name: &str) -> McpServerConfig {
    McpServerConfig {
        name: name.to_string(),
        transport: McpTransportConfig::Stdio {
            command: "unused".to_string(),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
        },
        disabled: false,
        timeout_ms: Some(5_000),
    }
}

fn mcp_config(names: &[&str]) -> McpConfig {
    let servers: Vec<McpServerConfig> = names.iter().map(|n| server_cfg(n)).collect();
    let fingerprint = compute_fingerprint(true, &servers, &[]);

    McpConfig {
        enabled: true,
        servers,
        disabled_servers: Vec::new(),
        files: Vec::new(),
        sources: BTreeMap::new(),
        warnings: Vec::new(),
        fingerprint,
    }
}

fn ctx_for(project: &str, cancel: CancellationToken) -> ToolCallContext {
    let mut ctx = ToolCallContext::minimal("call-1", cancel);
    ctx.project_id = Some(project.to_string());

    ctx
}

#[tokio::test]
async fn catalog_listing_load_mcp_tools_and_read_only_hints() {
    let saw_cancel = Arc::new(Mutex::new(false));
    let calls = Arc::new(Mutex::new(Vec::new()));

    let jira = Arc::new(FakeConnection {
        tools: vec![
            McpToolDescriptor {
                server: "jira".to_string(),
                name: "search".to_string(),
                description: Some("Search issues".to_string()),
                input_schema: json!({ "type": "object" }),
                read_only_hint: Some(true),
            },
            McpToolDescriptor {
                server: "jira".to_string(),
                name: "create_issue".to_string(),
                description: Some("Create issue".to_string()),
                input_schema: json!({ "type": "object" }),
                read_only_hint: Some(false),
            },
        ],
        fail_with_error: false,
        saw_cancel: Arc::clone(&saw_cancel),
        calls: Arc::clone(&calls),
    });

    let mut connections = BTreeMap::new();
    connections.insert("jira".to_string(), jira);

    let pool = Arc::new(McpPool::with_connector(Arc::new(FakeConnector {
        connections,
    })));
    pool.sync_project("proj-a", &mcp_config(&["jira", "broken"]))
        .await;

    let bridge = Arc::new(McpBridge::new(Arc::clone(&pool), "proj-a"));
    let listing = bridge.catalog_listing("proj-a").await;
    let listed_names: Vec<&str> = listing.iter().map(|t| t.namespaced_name.as_str()).collect();

    assert_eq!(
        listed_names,
        vec!["mcp_jira_create_issue", "mcp_jira_search"]
    );

    let mut registry = ToolRegistry::new();
    bridge.register_into("proj-a", &mut registry).await;

    assert!(registry.get(LOAD_MCP_TOOLS).is_some());
    assert!(registry.get("mcp_jira_search").unwrap().spec().read_only);
    assert!(
        !registry
            .get("mcp_jira_create_issue")
            .unwrap()
            .spec()
            .read_only
    );
    assert_eq!(
        registry.get("mcp_jira_search").unwrap().spec().description,
        "MCP server \"jira\": Search issues"
    );

    let all_names = vec![
        "read_file".to_string(),
        "load_mcp_tools".to_string(),
        "mcp_jira_search".to_string(),
        "mcp_jira_create_issue".to_string(),
    ];

    assert_eq!(
        bridge.select_active_tools("proj-a", &all_names, &[]),
        Some(vec!["read_file".to_string(), "load_mcp_tools".to_string()])
    );

    let outcome = registry
        .execute(
            LOAD_MCP_TOOLS,
            json!({ "names": ["mcp_jira_search", "mcp_missing_tool"] }),
            &ctx_for("proj-a", CancellationToken::new()),
        )
        .await;

    let ToolOutcome::Ok { output, .. } = outcome else {
        panic!("expected ok outcome, got {outcome:?}");
    };

    assert_eq!(output["loaded"], json!(["mcp_jira_search"]));
    assert_eq!(output["missing"], json!(["mcp_missing_tool"]));
    assert_eq!(output["unavailable"][0]["server"], "broken");

    assert_eq!(
        bridge.select_active_tools("proj-a", &all_names, &["mcp_jira_create_issue".to_string()]),
        Some(all_names.clone())
    );
    assert_eq!(
        bridge.script_callable_mcp_names("proj-a").await,
        vec!["mcp_jira_search".to_string()]
    );

    let trusted = Arc::new(McpBridge::new(pool, "proj-a").with_trusted_servers(["jira"]));
    let mut trusted_registry = ToolRegistry::new();
    trusted.register_into("proj-a", &mut trusted_registry).await;
    trusted_registry
        .execute(
            LOAD_MCP_TOOLS,
            json!({ "names": ["mcp_jira_search", "mcp_jira_create_issue"] }),
            &ctx_for("proj-a", CancellationToken::new()),
        )
        .await;

    assert_eq!(
        trusted.script_callable_mcp_names("proj-a").await,
        vec![
            "mcp_jira_create_issue".to_string(),
            "mcp_jira_search".to_string()
        ]
    );
}

#[tokio::test]
async fn namespaced_execution_forwards_results_errors_and_cancellation() {
    let saw_cancel = Arc::new(Mutex::new(false));
    let calls = Arc::new(Mutex::new(Vec::new()));

    let ok_conn = Arc::new(FakeConnection {
        tools: vec![McpToolDescriptor {
            server: "alpha".to_string(),
            name: "ping".to_string(),
            description: None,
            input_schema: json!({ "type": "object" }),
            read_only_hint: Some(true),
        }],
        fail_with_error: false,
        saw_cancel: Arc::clone(&saw_cancel),
        calls: Arc::clone(&calls),
    });

    let err_conn = Arc::new(FakeConnection {
        tools: vec![McpToolDescriptor {
            server: "beta".to_string(),
            name: "explode".to_string(),
            description: None,
            input_schema: json!({ "type": "object" }),
            read_only_hint: None,
        }],
        fail_with_error: true,
        saw_cancel: Arc::clone(&saw_cancel),
        calls: Arc::clone(&calls),
    });

    let mut connections = BTreeMap::new();
    connections.insert("alpha".to_string(), ok_conn);
    connections.insert("beta".to_string(), err_conn);

    let pool = Arc::new(McpPool::with_connector(Arc::new(FakeConnector {
        connections,
    })));
    pool.sync_project("proj-b", &mcp_config(&["alpha", "beta"]))
        .await;

    let bridge = Arc::new(McpBridge::new(pool, "proj-b"));
    let mut registry = ToolRegistry::new();
    bridge.register_into("proj-b", &mut registry).await;

    let ok_outcome = registry
        .execute(
            "mcp_alpha_ping",
            json!({ "n": 7 }),
            &ctx_for("proj-b", CancellationToken::new()),
        )
        .await;

    match ok_outcome {
        ToolOutcome::Ok {
            output,
            preliminary,
        } => {
            assert!(!preliminary);
            assert_eq!(output["content"][0]["text"], "called:ping");
            assert_eq!(output["structuredContent"]["args"]["n"], 7);
        }
        other => panic!("expected ok outcome, got {other:?}"),
    }

    let err_outcome = registry
        .execute(
            "mcp_beta_explode",
            json!({}),
            &ctx_for("proj-b", CancellationToken::new()),
        )
        .await;

    match err_outcome {
        ToolOutcome::Error { code, message } => {
            assert_eq!(code, "mcp_tool_error");
            assert_eq!(message, "remote boom");
        }
        other => panic!("expected error outcome, got {other:?}"),
    }

    let cancel = CancellationToken::new();
    cancel.cancel();

    let cancelled = registry
        .execute("mcp_alpha_ping", json!({}), &ctx_for("proj-b", cancel))
        .await;

    match cancelled {
        ToolOutcome::Error { code, .. } => assert_eq!(code, "mcp_cancelled"),
        other => panic!("expected cancelled error, got {other:?}"),
    }

    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn scoped_activation_isolates_runs_and_explorer_subagents_from_bridge() {
    let jira = Arc::new(FakeConnection {
        tools: vec![
            McpToolDescriptor {
                server: "jira".to_string(),
                name: "search".to_string(),
                description: Some("Search issues".to_string()),
                input_schema: json!({ "type": "object" }),
                read_only_hint: Some(true),
            },
            McpToolDescriptor {
                server: "jira".to_string(),
                name: "create_issue".to_string(),
                description: Some("Create issue".to_string()),
                input_schema: json!({ "type": "object" }),
                read_only_hint: Some(false),
            },
        ],
        fail_with_error: false,
        saw_cancel: Arc::new(Mutex::new(false)),
        calls: Arc::new(Mutex::new(Vec::new())),
    });

    let mut connections = BTreeMap::new();
    connections.insert("jira".to_string(), jira);

    let pool = Arc::new(McpPool::with_connector(Arc::new(FakeConnector {
        connections,
    })));
    pool.sync_project("proj-iso", &mcp_config(&["jira"])).await;

    let bridge = Arc::new(McpBridge::new(pool, "proj-iso"));
    let mut base = ToolRegistry::new();
    bridge.register_into("proj-iso", &mut base).await;

    let mut run_a_ctx = ctx_for("proj-iso", CancellationToken::new());
    run_a_ctx.run_id = Some("run-a".to_string());

    let _ = base
        .execute(
            LOAD_MCP_TOOLS,
            json!({ "names": ["mcp_jira_create_issue"] }),
            &run_a_ctx,
        )
        .await;

    assert_eq!(
        bridge.active_tool_names_for_scope("proj-iso", Some("run-a")),
        vec!["mcp_jira_create_issue".to_string()]
    );
    assert!(bridge
        .active_tool_names_for_scope("proj-iso", Some("run-b"))
        .is_empty());
    assert!(bridge.active_tool_names("proj-iso").is_empty());

    let catalog = codeberg_agent::subagents::RoleCatalog::new();
    let explorer = codeberg_agent::subagents::derive_role_tools(
        &codeberg_agent::subagents::SubagentRole::Explorer,
        &catalog,
        &base,
        1,
        1,
    );

    let sub_outcome = explorer
        .execute(
            LOAD_MCP_TOOLS,
            json!({ "names": ["mcp_jira_search", "mcp_jira_create_issue"] }),
            &ctx_for("proj-iso", CancellationToken::new()),
        )
        .await;

    let ToolOutcome::Ok { output, .. } = sub_outcome else {
        panic!("expected ok outcome, got {sub_outcome:?}");
    };

    assert_eq!(output["loaded"], json!(["mcp_jira_search"]));
    assert_eq!(output["missing"], json!(["mcp_jira_create_issue"]));
    assert!(bridge.active_tool_names("proj-iso").is_empty());

    bridge.reset_project("proj-iso");
    assert!(bridge
        .active_tool_names_for_scope("proj-iso", Some("run-a"))
        .is_empty());
}
