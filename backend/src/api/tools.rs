//! Validate tool calls against tools.json and dispatch them to the project.
use super::arguments::validate;
use super::{string, Backend, Error, Result, MISSING};
use crate::{index, workspace};
use axum::{body::Bytes, extract::State, Json};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) async fn call(State(s): State<Arc<Backend>>, bytes: Bytes) -> Result<Json<Value>> {
    let request: Value = serde_json::from_slice(&bytes).map_err(|_| Error(400, "INVALID_JSON"))?;
    let result = tokio::task::spawn_blocking(move || s.run(&request))
        .await
        .map_err(|_| Error(500, "INTERNAL"))??;
    Ok(Json(json!({"result":result})))
}

impl Backend {
    fn run(&self, req: &Value) -> Result<Value> {
        let name = string(req, "name");
        if name.is_empty() {
            return Err(Error(400, "MISSING_NAME"));
        }
        let tool = self
            .tools
            .iter()
            .find(|t| t["name"] == name)
            .ok_or(MISSING)?;
        let empty = json!({});
        let a = req.get("args").unwrap_or(&empty);
        validate(a, &tool["schema"])?;
        if matches!(
            name,
            "search_graph" | "trace_path" | "detect_changes" | "get_architecture"
        ) && !index::graph_enabled()
        {
            return Err(Error(501, "GRAPH_DISABLED"));
        }
        if name == "search" && !self.index.ready() {
            return Err(Error(503, "NOT_READY"));
        }
        if !self.index.parsed()
            && matches!(
                name,
                "find_symbol"
                    | "get_chunk"
                    | "file_outline"
                    | "search_graph"
                    | "trace_path"
                    | "get_architecture"
                    | "detect_changes"
            )
        {
            return Err(Error(503, "NOT_READY"));
        }
        match name {
            "hybrid_search" if !self.index.ready() => {
                self.index.snapshot.read().unwrap().lexical(a, &self.repos)
            }
            "search" | "hybrid_search" => {
                self.index
                    .snapshot
                    .read()
                    .unwrap()
                    .search(a, &self.repos, name == "hybrid_search")
            }
            "repos" => Ok(json!(self.repos)),
            "find_symbol" | "get_chunk" | "file_outline" | "search_graph" => {
                self.index.snapshot.read().unwrap().query(name, a)
            }
            "detect_changes" | "trace_path" | "get_architecture" | "find_references" => self
                .index
                .snapshot
                .read()
                .unwrap()
                .graph(name, a, &self.repos),
            _ => workspace::run(&self.repos, name, a),
        }
    }
}
