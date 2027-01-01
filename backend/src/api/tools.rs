//! Validate tool calls against tools.json and dispatch them to the project.

use super::arguments::validate;
use super::{string, Backend, Error, Result, INTERNAL, MISSING, NOT_READY};
use crate::{index, projects::ProjectLease, workspace};
use axum::{body::Bytes, extract::State, Extension, Json};
use serde_json::{json, Value};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const GRAPH_DISABLED: Error = Error::new(
    501,
    "GRAPH_DISABLED",
    "graph disabled; set CBERG_GRAPH=on, or use grep and find_symbol",
);

pub(super) async fn call(
    State(backend): State<Arc<Backend>>,
    project: Option<Extension<ProjectLease>>,
    bytes: Bytes,
) -> Result<Json<Value>> {
    let request: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Error::new(400, "INVALID_JSON", "invalid json"))?;

    // Dropping the HTTP future does not stop a blocking filesystem task.
    let cancel = (string(&request, "name") == "read_file").then(CancellationToken::new);
    let _guard = cancel.clone().map(CancellationToken::drop_guard);

    tokio::task::spawn_blocking(move || {
        // The HTTP handler can be dropped while a filesystem call is still blocked.
        let _project = project;
        let result = backend.run(&request, None, cancel.as_ref())?;
        if let Some(spill) = super::spill::prepare(&request, &result) {
            return Ok(Json(json!({"spill":spill})));
        }
        Ok(Json(json!({"result":result})))
    })
    .await
    .map_err(|_| INTERNAL)?
}

impl Backend {
    pub(super) fn run(
        &self,
        request: &Value,
        snapshot: Option<&index::Index>,
        cancel: Option<&CancellationToken>,
    ) -> Result<Value> {
        let name = string(request, "name");
        if name.is_empty() {
            return Err(Error::new(400, "MISSING_NAME", "missing name"));
        }

        let tool = self
            .tools
            .iter()
            .find(|tool| tool["name"] == name)
            .ok_or_else(|| MISSING.with(format!("unknown tool {name:?}")))?;
        let empty = json!({});
        let args = &validate(request.get("args").unwrap_or(&empty), &tool["schema"])?;

        self.check_availability(name, args)?;
        self.index.warm();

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
            "find_symbol" | "get_chunk" | "file_outline" | "search_graph" => match snapshot {
                Some(index) => index.query(name, args),
                None => self.index.snapshot().query(name, args),
            },
            "find_references" => match self.graph_unavailable() {
                Some(error) => {
                    let message = error.message().to_owned();
                    self.index
                        .snapshot()
                        .text_references(args, &self.repos, message)
                }
                None => self.index.snapshot().graph(name, args, &self.repos),
            },
            "detect_changes" | "trace_path" | "get_architecture" => {
                self.index.snapshot().graph(name, args, &self.repos)
            }
            _ => workspace::run(&self.repos, name, args, cancel),
        }
    }

    fn graph_unavailable(&self) -> Option<Error> {
        if !index::graph_enabled() {
            return Some(GRAPH_DISABLED);
        }

        (!self.index.parsed()).then_some(NOT_READY)
    }

    fn check_availability(&self, name: &str, args: &Value) -> Result<()> {
        // Reference lookup and hybrid search can fall back to text during startup.
        let needs_graph = matches!(
            name,
            "search_graph" | "trace_path" | "detect_changes" | "get_architecture"
        );
        let filters_kinds = name == "hybrid_search" && !string(args, "kind").is_empty();
        let needs_parse = needs_graph
            || filters_kinds
            || matches!(name, "find_symbol" | "get_chunk" | "file_outline");

        if needs_graph && !index::graph_enabled() {
            return Err(GRAPH_DISABLED);
        }

        if (needs_parse && !self.index.parsed()) || (name == "search" && !self.index.ready()) {
            return Err(NOT_READY);
        }

        Ok(())
    }
}
