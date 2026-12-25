//! Validate tool calls against tools.json and dispatch them to the project.

use super::arguments::validate;
use super::{string, Backend, Error, Result, MISSING};
use crate::{index, workspace};
use axum::{body::Bytes, extract::State, Json};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) async fn call(State(backend): State<Arc<Backend>>, bytes: Bytes) -> Result<Json<Value>> {
    let request: Value = serde_json::from_slice(&bytes).map_err(|_| Error(400, "INVALID_JSON"))?;
    let result = tokio::task::spawn_blocking(move || backend.run(&request))
        .await
        .map_err(|_| Error(500, "INTERNAL"))??;

    Ok(Json(json!({ "result": result })))
}

impl Backend {
    fn run(&self, request: &Value) -> Result<Value> {
        let name = string(request, "name");
        if name.is_empty() {
            return Err(Error(400, "MISSING_NAME"));
        }

        let tool = self
            .tools
            .iter()
            .find(|tool| tool["name"] == name)
            .ok_or(MISSING)?;
        let empty = json!({});
        let args = request.get("args").unwrap_or(&empty);

        validate(args, &tool["schema"])?;
        self.check_availability(name)?;

        match name {
            "repos" => Ok(json!(self.repos)),
            "hybrid_search" if !self.index.ready() => {
                self.index.snapshot().lexical(args, &self.repos)
            }
            "search" | "hybrid_search" => {
                self.index
                    .snapshot()
                    .search(args, &self.repos, name == "hybrid_search")
            }
            "find_symbol" | "get_chunk" | "file_outline" | "search_graph" => {
                self.index.snapshot().query(name, args)
            }
            "detect_changes" | "trace_path" | "get_architecture" | "find_references" => {
                self.index.snapshot().graph(name, args, &self.repos)
            }
            _ => workspace::run(&self.repos, name, args),
        }
    }

    fn check_availability(&self, name: &str) -> Result<()> {
        // Reference lookup and hybrid search can fall back to text during startup.
        let needs_graph = matches!(
            name,
            "search_graph" | "trace_path" | "detect_changes" | "get_architecture"
        );
        let needs_parse =
            needs_graph || matches!(name, "find_symbol" | "get_chunk" | "file_outline");

        if needs_graph && !index::graph_enabled() {
            return Err(Error(501, "GRAPH_DISABLED"));
        }

        if (needs_parse && !self.index.parsed()) || (name == "search" && !self.index.ready()) {
            return Err(Error(503, "NOT_READY"));
        }

        Ok(())
    }
}
