use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use codeberg_mcp::{
    assign_namespaced_tools, builtin_database_server, compute_fingerprint,
    discover_mcp_config_paths, interpolate_mcp_string, is_deferred_mcp_tool, mcp_config_from_env,
    mcp_tool_name, parse_mcp_json, BuiltinDatabaseOptions, McpConfigIo, McpError,
    McpInterpolateContext, McpServerConfig, McpToolDescriptor, McpTransportConfig,
    McpTransportKind, ParseMcpJsonOptions, RmcpClient, DBMCP_SERVER_NAME, MAX_TOOL_NAME,
};
use serde_json::json;

fn test_ctx() -> McpInterpolateContext {
    let mut env = BTreeMap::new();
    env.insert("TOKEN".to_string(), "secret".to_string());
    env.insert("EMPTY".to_string(), String::new());

    McpInterpolateContext {
        env,
        workspace_folder: PathBuf::from("/proj"),
        user_home: PathBuf::from("/home/me"),
    }
}

fn present_io<'a>(
    existing: &'a BTreeSet<PathBuf>,
    files: &'a BTreeMap<PathBuf, String>,
) -> (
    impl Fn(&Path) -> bool + 'a,
    impl Fn(&Path) -> Option<String> + 'a,
) {
    let exists = move |path: &Path| existing.contains(path);
    let read_file = move |path: &Path| files.get(path).cloned();

    (exists, read_file)
}

#[test]
fn namespacing_matches_ts_rules_and_avoids_collisions() {
    assert_eq!(
        mcp_tool_name("github", "list_issues"),
        "mcp_github_list_issues"
    );
    assert_eq!(mcp_tool_name("my-srv", "get.item"), "mcp_my_srv_get_item");
    assert_eq!(mcp_tool_name("!!!", "///"), "mcp_server_tool");
    assert!(is_deferred_mcp_tool("mcp_github_list_issues"));
    assert!(!is_deferred_mcp_tool("grep"));

    let long_tool = "a".repeat(80);
    let truncated = mcp_tool_name("srv", &long_tool);
    assert_eq!(truncated.len(), MAX_TOOL_NAME);
    assert!(truncated.starts_with("mcp_srv_"));

    let long_server = "s".repeat(60);
    let hashed = mcp_tool_name(&long_server, "ping");
    assert!(hashed.starts_with("mcp_"));
    assert!(hashed.len() <= MAX_TOOL_NAME);
    assert_ne!(hashed, mcp_tool_name(&long_server, "pong"));

    let tools = vec![
        McpToolDescriptor {
            server: "a-b".to_string(),
            name: "read".to_string(),
            description: None,
            input_schema: json!({}),
            read_only_hint: None,
        },
        McpToolDescriptor {
            server: "a_b".to_string(),
            name: "read".to_string(),
            description: None,
            input_schema: json!({}),
            read_only_hint: None,
        },
        McpToolDescriptor {
            server: "clean".to_string(),
            name: "ping".to_string(),
            description: None,
            input_schema: json!({}),
            read_only_hint: None,
        },
    ];

    let assigned = assign_namespaced_tools(tools);
    let names: BTreeSet<String> = assigned
        .iter()
        .map(|entry| entry.namespaced_name.clone())
        .collect();

    assert_eq!(names.len(), 3);
    assert!(names.contains("mcp_clean_ping"));
    assert!(names.iter().all(|name| name.len() <= MAX_TOOL_NAME));
}

#[test]
fn parses_stdio_http_sse_alias_and_interpolation() {
    let ctx = test_ctx();
    let doc = json!({
        "servers": {
            "collide": { "command": "from-servers" },
            "from_alias": { "command": "alias-cmd" }
        },
        "mcpServers": {
            "collide": {
                "command": "${userHome}/bin/mcp",
                "args": ["--token", "${env:TOKEN}"],
                "cwd": "${workspaceFolder}/tools",
                "timeoutMs": 5000
            },
            "docs": {
                "type": "streamable-http",
                "url": "https://example.com/mcp?ws=${workspaceFolder}",
                "headers": { "Authorization": "Bearer ${env:TOKEN}" }
            },
            "legacy_inferred": { "url": "https://example.com/sse" },
            "legacy_explicit": { "type": "sse", "url": "https://example.com/mcp" },
            "off": { "command": "node", "disabled": true },
            "empty": {}
        }
    });

    let parsed = parse_mcp_json(&doc.to_string(), &ctx, &ParseMcpJsonOptions::default());
    let by_name: BTreeMap<&str, &McpServerConfig> = parsed
        .servers
        .iter()
        .map(|srv| (srv.name.as_str(), srv))
        .collect();

    assert!(parsed.warnings.iter().any(|w| w.contains("empty")));
    assert!(by_name.contains_key("from_alias"));
    assert!(!by_name.contains_key("off"));
    assert!(parsed.suppressed.contains(&"off".to_string()));

    let collide = by_name["collide"];
    assert_eq!(collide.timeout_ms, Some(5000));
    match &collide.transport {
        McpTransportConfig::Stdio {
            command, args, cwd, ..
        } => {
            assert_eq!(command, "/home/me/bin/mcp");
            assert_eq!(args, &vec!["--token".to_string(), "secret".to_string()]);
            assert_eq!(cwd.as_deref(), Some(Path::new("/proj/tools")));
        }
        other => panic!("expected stdio, got {other:?}"),
    }

    match &by_name["docs"].transport {
        McpTransportConfig::StreamableHttp { url, headers } => {
            assert_eq!(url, "https://example.com/mcp?ws=/proj");
            assert_eq!(
                headers.get("Authorization").map(String::as_str),
                Some("Bearer secret")
            );
        }
        other => panic!("expected http, got {other:?}"),
    }

    assert_eq!(by_name["legacy_inferred"].kind(), McpTransportKind::Sse);
    assert_eq!(by_name["legacy_explicit"].kind(), McpTransportKind::Sse);

    assert_eq!(interpolate_mcp_string("x=${env:TOKEN}", &ctx), "x=secret");
    assert_eq!(interpolate_mcp_string("${TOKEN}", &ctx), "secret");
    assert_eq!(interpolate_mcp_string("${input:foo}", &ctx), "");
    assert_eq!(interpolate_mcp_string("${env:MISSING}", &ctx), "");
    assert_eq!(
        interpolate_mcp_string("keep-${}-here", &ctx),
        "keep-${}-here"
    );
    assert_eq!(
        interpolate_mcp_string("keep-${  }-here", &ctx),
        "keep-${  }-here"
    );
}

#[test]
fn parses_env_file_and_invalid_json_warnings() {
    let ctx = test_ctx();
    let env_text = "# comment\nexport FOO=\"bar\"\nSECRET=${env:TOKEN}\n";
    let read_file = |path: &Path| (path == Path::new("/cfg/.env")).then(|| env_text.to_string());
    let opts = ParseMcpJsonOptions {
        config_dir: Some(Path::new("/cfg")),
        read_file: Some(&read_file),
    };
    let doc = json!({
        "mcpServers": {
            "local": {
                "command": "srv",
                "envFile": ".env",
                "env": { "FOO": "override" }
            }
        }
    });

    let parsed = parse_mcp_json(&doc.to_string(), &ctx, &opts);
    assert!(parsed.warnings.is_empty());

    match &parsed.servers[0].transport {
        McpTransportConfig::Stdio { env, .. } => {
            assert_eq!(env.get("FOO").map(String::as_str), Some("override"));
            assert_eq!(env.get("SECRET").map(String::as_str), Some("secret"));
        }
        other => panic!("expected stdio, got {other:?}"),
    }

    let invalid = parse_mcp_json("{not json", &ctx, &ParseMcpJsonOptions::default());
    assert!(invalid.servers.is_empty());
    assert!(!invalid.warnings.is_empty());
}

#[test]
fn discovers_and_merges_configs_in_precedence_order_with_fingerprint() {
    let home = PathBuf::from("/codeberg-home");
    let repo = PathBuf::from("/repo");
    let project_home = PathBuf::from("/proj-home");
    let extra = PathBuf::from("/home/me/extra.json");
    let checkout = PathBuf::from("/checkout");

    let home_file = home.join("mcp.json");
    let cursor_file = repo.join(".cursor/mcp.json");
    let codeberg_file = repo.join(".codeberg/mcp.json");
    let checkout_cursor = checkout.join(".cursor/mcp.json");
    let project_file = project_home.join("mcp.json");
    let disabled_file = project_home.join("mcp-disabled.json");

    let existing: BTreeSet<PathBuf> = [
        home_file.clone(),
        cursor_file.clone(),
        codeberg_file.clone(),
        checkout_cursor,
        extra.clone(),
        project_file.clone(),
    ]
    .into_iter()
    .collect();

    let mut files = BTreeMap::new();
    files.insert(
        home_file.clone(),
        json!({
            "mcpServers": {
                "github": { "command": "from-home" },
                "muted": { "command": "mute-me" }
            }
        })
        .to_string(),
    );
    files.insert(
        cursor_file.clone(),
        json!({ "mcpServers": { "github": { "command": "from-cursor" } } }).to_string(),
    );
    files.insert(
        codeberg_file.clone(),
        json!({ "mcpServers": { "github": { "command": "from-codeberg" } } }).to_string(),
    );
    files.insert(
        extra.clone(),
        json!({ "mcpServers": { "github": { "command": "from-extra" } } }).to_string(),
    );
    files.insert(
        project_file.clone(),
        json!({ "mcpServers": { "proj": { "command": "proj-cmd" } } }).to_string(),
    );
    files.insert(disabled_file, json!({ "disabled": ["muted"] }).to_string());

    let (exists, read_file) = present_io(&existing, &files);
    let discovered = discover_mcp_config_paths(
        &home,
        std::slice::from_ref(&repo),
        &checkout,
        std::slice::from_ref(&extra),
        &exists,
    );
    assert_eq!(
        discovered,
        vec![home_file, cursor_file, codeberg_file, extra]
    );

    let mut env = BTreeMap::new();
    env.insert("CODEBERG_HOME".to_string(), home.display().to_string());
    env.insert(
        "CODEBERG_ROOTS".to_string(),
        format!("repo\t{}", repo.display()),
    );
    env.insert(
        "CODEBERG_MCP_CONFIG".to_string(),
        "~/extra.json".to_string(),
    );
    env.insert(
        "CODEBERG_PROJECT_HOME".to_string(),
        project_home.display().to_string(),
    );

    let io = McpConfigIo {
        exists: &exists,
        read_file: &read_file,
    };
    let cfg = mcp_config_from_env(&env, &checkout, Path::new("/home/me"), &io);

    assert!(cfg.enabled);
    assert_eq!(cfg.disabled_servers.len(), 1);
    assert_eq!(cfg.disabled_servers[0].name, "muted");
    assert_eq!(cfg.servers.len(), 2);

    let github = cfg.servers.iter().find(|s| s.name == "github").unwrap();
    match &github.transport {
        McpTransportConfig::Stdio { command, cwd, .. } => {
            assert_eq!(command, "from-extra");
            assert_eq!(cwd.as_deref(), Some(repo.as_path()));
        }
        other => panic!("expected stdio, got {other:?}"),
    }

    let mut reversed = cfg.servers.clone();
    reversed.reverse();
    assert_eq!(
        cfg.fingerprint,
        compute_fingerprint(true, &reversed, &cfg.disabled_servers)
    );
    assert_ne!(
        cfg.fingerprint,
        compute_fingerprint(true, &cfg.servers, &[])
    );
    assert_ne!(
        cfg.fingerprint,
        compute_fingerprint(false, &cfg.servers, &cfg.disabled_servers)
    );

    env.insert("CODEBERG_MCP_USE".to_string(), "false".to_string());
    let off = mcp_config_from_env(&env, &checkout, Path::new("/home/me"), &io);
    assert!(!off.enabled);
    assert!(off.servers.is_empty());
}

#[test]
fn resolves_builtin_dbmcp_and_allows_mcp_json_override() {
    let home = PathBuf::from("/cfg");
    let root = PathBuf::from("/codeberg");
    let spec_yml = home.join("spec.yml");
    let spec_yaml = home.join("spec.yaml");
    let bin = root.join("build/dbmcp");
    let existing: BTreeSet<PathBuf> = [
        spec_yml.clone(),
        spec_yaml.clone(),
        bin.clone(),
        root.join("Makefile"),
        root.join("agent"),
    ]
    .into_iter()
    .collect();
    let exists = |path: &Path| existing.contains(path);

    let mut env = BTreeMap::new();
    env.insert("CODEBERG_DBMCP_USE".to_string(), "true".to_string());
    env.insert(
        "POSTGRES_URI".to_string(),
        "postgres://localhost/app".to_string(),
    );

    let res = builtin_database_server(&BuiltinDatabaseOptions {
        env: &env,
        home: &home,
        user_home: Path::new("/home/me"),
        cwd: &root,
        exists: &exists,
    });
    assert!(res.warnings.is_empty());
    let server = res.server.expect("dbmcp server should resolve");
    assert_eq!(server.name, DBMCP_SERVER_NAME);
    match &server.transport {
        McpTransportConfig::Stdio {
            command, args, env, ..
        } => {
            assert_eq!(command, &bin.to_string_lossy());
            assert_eq!(
                args,
                &vec!["-spec".to_string(), spec_yml.to_string_lossy().into_owned()]
            );
            assert_eq!(
                env.get("POSTGRES_URI").map(String::as_str),
                Some("postgres://localhost/app")
            );
        }
        other => panic!("expected stdio, got {other:?}"),
    }

    let missing = builtin_database_server(&BuiltinDatabaseOptions {
        env: &env,
        home: &home,
        user_home: Path::new("/home/me"),
        cwd: Path::new("/empty"),
        exists: &|_| false,
    });
    assert!(missing.server.is_none());
    assert!(missing.warnings.iter().any(|w| w.contains("spec.yml")));
    assert!(missing.warnings.iter().any(|w| w.contains("dbmcp binary")));

    let override_file = home.join("mcp.json");
    let mut override_existing = existing.clone();
    override_existing.insert(override_file.clone());
    let mut override_files = BTreeMap::new();
    override_files.insert(
        override_file,
        json!({
            "mcpServers": {
                "databases": { "command": "custom-dbmcp", "args": ["--other"] }
            }
        })
        .to_string(),
    );
    let (ov_exists, ov_read) = present_io(&override_existing, &override_files);
    env.insert("CODEBERG_HOME".to_string(), home.display().to_string());

    let cfg = mcp_config_from_env(
        &env,
        &root,
        Path::new("/home/me"),
        &McpConfigIo {
            exists: &ov_exists,
            read_file: &ov_read,
        },
    );
    let db = cfg
        .servers
        .iter()
        .find(|s| s.name == DBMCP_SERVER_NAME)
        .unwrap();
    match &db.transport {
        McpTransportConfig::Stdio { command, args, .. } => {
            assert_eq!(command, "custom-dbmcp");
            assert_eq!(args, &vec!["--other".to_string()]);
        }
        other => panic!("expected stdio, got {other:?}"),
    }
}

#[test]
fn discovers_git_root_when_no_indexed_roots_are_set() {
    let home = PathBuf::from("/home/me/.codeberg");
    let project = PathBuf::from("/workspace/app");
    let nested = project.join("src/deep");
    let cursor_mcp = project.join(".cursor/mcp.json");
    let existing: BTreeSet<PathBuf> = [project.join(".git"), cursor_mcp.clone()]
        .into_iter()
        .collect();
    let exists = |path: &Path| existing.contains(path);

    let discovered = discover_mcp_config_paths(&home, &[], &nested, &[], &exists);
    assert_eq!(discovered, vec![cursor_mcp]);
}

#[test]
fn disambiguates_truncated_long_tool_name_collisions() {
    let long_prefix = format!("tool_{}", "x".repeat(70));
    let long_collisions = vec![
        McpToolDescriptor {
            server: "srv".to_string(),
            name: format!("{long_prefix}_one"),
            description: None,
            input_schema: json!({}),
            read_only_hint: None,
        },
        McpToolDescriptor {
            server: "srv".to_string(),
            name: format!("{long_prefix}_two"),
            description: None,
            input_schema: json!({}),
            read_only_hint: None,
        },
    ];
    let long_assigned = assign_namespaced_tools(long_collisions);
    assert_ne!(
        long_assigned[0].namespaced_name,
        long_assigned[1].namespaced_name
    );
    assert!(long_assigned
        .iter()
        .all(|entry| entry.namespaced_name.len() <= MAX_TOOL_NAME));
}

#[test]
fn handles_dbmcp_spec_yaml_fallback_explicit_spec_and_disabled_warning_suppression() {
    let home = PathBuf::from("/cfg");
    let yaml = home.join("spec.yaml");
    let custom = PathBuf::from("/home/me").join("custom.yml");
    let bin = PathBuf::from("/opt/dbmcp");
    let existing: BTreeSet<PathBuf> = [yaml.clone(), custom.clone(), bin.clone()]
        .into_iter()
        .collect();
    let exists = |path: &Path| existing.contains(path);

    let mut env = BTreeMap::new();
    env.insert("CODEBERG_HOME".to_string(), home.display().to_string());
    env.insert("CODEBERG_DBMCP_USE".to_string(), "on".to_string());
    env.insert("CODEBERG_DBMCP_BIN".to_string(), bin.display().to_string());
    env.insert("CODEBERG_MCP_USE".to_string(), "false".to_string());

    let fallback = builtin_database_server(&BuiltinDatabaseOptions {
        env: &env,
        home: &home,
        user_home: Path::new("/home/me"),
        cwd: &home,
        exists: &exists,
    });
    assert!(fallback.warnings.is_empty());
    match &fallback.server.unwrap().transport {
        McpTransportConfig::Stdio { args, .. } => {
            assert_eq!(args, &vec!["-spec".to_string(), yaml.display().to_string()]);
        }
        other => panic!("expected stdio, got {other:?}"),
    }

    env.insert(
        "CODEBERG_DBMCP_SPEC".to_string(),
        "~/custom.yml".to_string(),
    );
    let explicit = builtin_database_server(&BuiltinDatabaseOptions {
        env: &env,
        home: &home,
        user_home: Path::new("/home/me"),
        cwd: &home,
        exists: &exists,
    });
    match &explicit.server.unwrap().transport {
        McpTransportConfig::Stdio { args, .. } => {
            assert_eq!(
                args,
                &vec!["-spec".to_string(), custom.display().to_string()]
            );
        }
        other => panic!("expected stdio, got {other:?}"),
    }

    // Disabling `databases` in mcp-disabled.json suppresses missing binary/spec warnings.
    let proj_home = PathBuf::from("/proj-home");
    let disabled_file = proj_home.join("mcp-disabled.json");
    let mut env_missing = BTreeMap::new();
    env_missing.insert(
        "CODEBERG_PROJECT_HOME".to_string(),
        proj_home.display().to_string(),
    );
    env_missing.insert("CODEBERG_DBMCP_USE".to_string(), "yes".to_string());
    env_missing.insert("CODEBERG_MCP_USE".to_string(), "false".to_string());
    let read_disabled = |path: &Path| {
        (path == disabled_file).then(|| json!({ "disabled": ["databases"] }).to_string())
    };
    let suppressed = mcp_config_from_env(
        &env_missing,
        Path::new("/empty"),
        Path::new("/home/me"),
        &McpConfigIo {
            exists: &|_| false,
            read_file: &read_disabled,
        },
    );
    assert!(suppressed.warnings.is_empty());
}

#[tokio::test]
async fn legacy_sse_transport_returns_unsupported_transport_error() {
    let server = McpServerConfig {
        name: "legacy".to_string(),
        transport: McpTransportConfig::Sse {
            url: "https://example.com/sse".to_string(),
            headers: BTreeMap::new(),
        },
        disabled: false,
        timeout_ms: None,
    };

    let err = match RmcpClient::connect(&server).await {
        Ok(_) => panic!("legacy SSE should return UnsupportedTransport"),
        Err(err) => err,
    };
    assert_eq!(err.code(), "unsupported_mcp_transport");
    assert!(matches!(err, McpError::UnsupportedTransport { .. }));
    let msg = err.to_string();
    assert!(msg.contains("Streamable HTTP"));
    assert!(msg.contains("/mcp"));
}

#[test]
fn debug_redacts_env_and_header_values_on_mcp_config_types() {
    let mut env = BTreeMap::new();
    env.insert("API_TOKEN".to_string(), "super-secret-env-val".to_string());
    let stdio = McpTransportConfig::Stdio {
        command: "mcp-bin".to_string(),
        args: vec!["--flag".to_string()],
        env: env.clone(),
        cwd: None,
    };
    let stdio_dbg = format!("{stdio:?}");
    assert!(stdio_dbg.contains("API_TOKEN"));
    assert!(!stdio_dbg.contains("super-secret-env-val"));

    let mut headers = BTreeMap::new();
    headers.insert(
        "Authorization".to_string(),
        "Bearer top-secret-http-val".to_string(),
    );
    let http = McpTransportConfig::StreamableHttp {
        url: "https://example.test/mcp".to_string(),
        headers: headers.clone(),
    };
    let http_dbg = format!("{http:?}");
    assert!(http_dbg.contains("Authorization"));
    assert!(!http_dbg.contains("top-secret-http-val"));

    let sse = McpTransportConfig::Sse {
        url: "https://example.test/sse".to_string(),
        headers,
    };
    let sse_dbg = format!("{sse:?}");
    assert!(sse_dbg.contains("Authorization"));
    assert!(!sse_dbg.contains("top-secret-http-val"));

    let ctx = McpInterpolateContext {
        env,
        workspace_folder: PathBuf::from("/proj"),
        user_home: PathBuf::from("/home/me"),
    };
    let ctx_dbg = format!("{ctx:?}");
    assert!(ctx_dbg.contains("API_TOKEN"));
    assert!(!ctx_dbg.contains("super-secret-env-val"));
}

#[test]
fn builtin_dbmcp_discovers_rust_prebuilt_layouts_and_exe_dir_fallback() {
    for markers in [
        vec!["Cargo.toml", "backend"],
        vec!["Makefile", "backend"],
        vec!["web-ui", "build/dbmcp"],
    ] {
        let root = PathBuf::from("/opt/codeberg");
        let bin = root.join("build/dbmcp");
        let mut existing: BTreeSet<PathBuf> = markers.into_iter().map(|m| root.join(m)).collect();
        existing.insert(bin.clone());
        let exists = |path: &Path| existing.contains(path);

        let found_cwd = codeberg_mcp::find_builtin_dbmcp_binary(&root, None, &exists);
        assert_eq!(found_cwd.as_deref(), Some(bin.as_path()));

        let exe_dir = root.join("target/release");
        let found_exe = codeberg_mcp::find_builtin_dbmcp_binary(
            Path::new("/unrelated/user-proj"),
            Some(&exe_dir),
            &exists,
        );
        assert_eq!(found_exe.as_deref(), Some(bin.as_path()));
    }
}

#[test]
fn higher_precedence_disabled_entry_suppresses_earlier_server_and_url_kind_checks_path_only() {
    let home = PathBuf::from("/home/me/.codeberg");
    let repo = PathBuf::from("/repo");
    let home_file = home.join("mcp.json");
    let repo_file = repo.join(".codeberg/mcp.json");

    let existing: BTreeSet<PathBuf> = [home_file.clone(), repo_file.clone()].into_iter().collect();
    let mut files = BTreeMap::new();
    files.insert(
        home_file,
        json!({
            "mcpServers": {
                "alpha": { "command": "alpha-cmd" },
                "beta": { "command": "beta-cmd" },
                "host_sse": { "url": "https://sse/mcp" },
                "query_sse": { "url": "https://example.com/mcp?cb=https://x/sse" },
                "frag_sse": { "url": "https://example.com/mcp#sse" },
                "path_sse": { "url": "https://example.com/api/sse" }
            }
        })
        .to_string(),
    );
    files.insert(
        repo_file,
        json!({
            "mcpServers": {
                "alpha": { "disabled": true },
                "beta": { "enabled": false }
            }
        })
        .to_string(),
    );

    let (exists, read_file) = present_io(&existing, &files);
    let mut env = BTreeMap::new();
    env.insert("CODEBERG_HOME".to_string(), home.display().to_string());
    env.insert(
        "CODEBERG_ROOTS".to_string(),
        format!("repo\t{}", repo.display()),
    );

    let cfg = mcp_config_from_env(
        &env,
        &repo,
        Path::new("/home/me"),
        &McpConfigIo {
            exists: &exists,
            read_file: &read_file,
        },
    );

    assert!(cfg.warnings.is_empty());
    assert!(cfg.disabled_servers.is_empty());
    assert!(!cfg
        .servers
        .iter()
        .any(|s| s.name == "alpha" || s.name == "beta"));
    assert!(!cfg.sources.contains_key("alpha"));
    assert!(!cfg.sources.contains_key("beta"));

    let by_name: BTreeMap<&str, &McpServerConfig> =
        cfg.servers.iter().map(|s| (s.name.as_str(), s)).collect();
    assert_eq!(by_name["host_sse"].kind(), McpTransportKind::Http);
    assert_eq!(by_name["query_sse"].kind(), McpTransportKind::Http);
    assert_eq!(by_name["frag_sse"].kind(), McpTransportKind::Http);
    assert_eq!(by_name["path_sse"].kind(), McpTransportKind::Sse);
}
