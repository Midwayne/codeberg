//! Native `ToolExecutor` wrappers for Excalidraw canvas and web tools.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use codeberg_agent::tools::canvas::{
    canvas_tool_specs, execute_canvas_tool, CanvasRecovery, CanvasStore,
};
use codeberg_agent::tools::web::{
    execute_fetch_url, execute_web_search, web_tool_specs, SearxngProvider, WebConfig,
    WebSearchProvider,
};
use codeberg_agent::{ToolCallContext, ToolExecutor, ToolOutcome, ToolRegistry, ToolSpec};
use serde_json::Value;

/// Registers `canvas_*` tools when canvas is enabled for the project.
pub(crate) fn register_canvas_tools(
    registry: &mut ToolRegistry,
    store: Arc<CanvasStore>,
    chat_id: &str,
) {
    let recovery = Arc::new(Mutex::new(CanvasRecovery::new()));

    for spec in canvas_tool_specs(&store) {
        let operation = spec.name.strip_prefix("canvas_").unwrap_or(spec.name);
        registry.register(Arc::new(CanvasTool {
            name: spec.name,
            operation: operation.to_owned(),
            description: spec.description,
            input_schema: spec.input_schema,
            store: Arc::clone(&store),
            chat_id: chat_id.to_owned(),
            recovery: Arc::clone(&recovery),
        }));
    }
}

struct CanvasTool {
    name: &'static str,
    operation: String,
    description: &'static str,
    input_schema: Value,
    store: Arc<CanvasStore>,
    chat_id: String,
    recovery: Arc<Mutex<CanvasRecovery>>,
}

#[async_trait]
impl ToolExecutor for CanvasTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_owned(),
            description: self.description.to_owned(),
            input_schema: self.input_schema.clone(),
            read_only: self.operation == "get",
            title: None,
        }
    }

    async fn execute(&self, args: Value, _ctx: &ToolCallContext) -> ToolOutcome {
        let mut recovery = self
            .recovery
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let value = execute_canvas_tool(
            &self.store,
            &self.chat_id,
            &self.operation,
            &args,
            &mut recovery,
        );

        if let Some(code) = value.get("code").and_then(Value::as_str) {
            let message = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Canvas operation failed.")
                .to_owned();

            return ToolOutcome::error(code, message);
        }

        ToolOutcome::ok(value)
    }
}

/// Registers `fetch_url` and `web_search` honoring `WebConfig` and `tool-settings.json`.
pub(crate) fn register_web_tools(registry: &mut ToolRegistry, config: WebConfig) -> (bool, bool) {
    let search_provider: Option<Arc<dyn WebSearchProvider>> =
        if config.enabled && config.search_enabled && !config.searxng_url.is_empty() {
            SearxngProvider::new(config.searxng_url.clone(), config.timeout_ms)
                .ok()
                .map(|provider| Arc::new(provider) as Arc<dyn WebSearchProvider>)
        } else {
            None
        };

    let has_search = search_provider.is_some();

    for spec in web_tool_specs(&config) {
        if spec.name == "web_search" && !has_search {
            continue;
        }

        registry.register(Arc::new(WebTool {
            name: spec.name,
            description: spec.description,
            input_schema: spec.input_schema,
            config: config.clone(),
            search: search_provider.clone(),
        }));
    }

    (config.enabled, has_search)
}

struct WebTool {
    name: &'static str,
    description: &'static str,
    input_schema: Value,
    config: WebConfig,
    search: Option<Arc<dyn WebSearchProvider>>,
}

#[async_trait]
impl ToolExecutor for WebTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.name.to_owned(),
            description: self.description.to_owned(),
            input_schema: self.input_schema.clone(),
            read_only: true,
            title: None,
        }
    }

    async fn execute(&self, args: Value, ctx: &ToolCallContext) -> ToolOutcome {
        match self.name {
            "fetch_url" => {
                let Some(url) = args.get("url").and_then(Value::as_str) else {
                    return ToolOutcome::error("invalid_web_input", "url string is required.");
                };

                match execute_fetch_url(url, &self.config, &ctx.cancel).await {
                    Ok(value) => ToolOutcome::ok(value),
                    Err(err) => ToolOutcome::error(err.code(), err.to_string()),
                }
            }
            "web_search" => {
                let Some(query) = args.get("query").and_then(Value::as_str) else {
                    return ToolOutcome::error("invalid_web_input", "query string is required.");
                };
                let count = args
                    .get("count")
                    .and_then(Value::as_u64)
                    .map(|value| value as usize);
                let Some(provider) = &self.search else {
                    return ToolOutcome::error("web_search_disabled", "Web search is unavailable.");
                };

                match execute_web_search(query, count, &self.config, provider.as_ref(), &ctx.cancel)
                    .await
                {
                    Ok(value) => ToolOutcome::ok(value),
                    Err(err) => ToolOutcome::error(err.code(), err.to_string()),
                }
            }
            other => ToolOutcome::error("unknown_tool", format!("Unknown web tool: {other}")),
        }
    }
}
