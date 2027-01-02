//! Native standalone tool settings, browser supervisor hub, and unmanaged update handlers.
use super::http_util::{json_ok, json_status, require_same_origin};
use crate::web::{accepts_json, text, update::BrowserUpdates, JSON_HEADERS};
use axum::body::to_bytes;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use codeberg_agent::tools::browser::{BrowserConfig, BrowserSupervisor};
use codeberg_d::managed_search::{Operation, PublicStatus, SearchBridge};
use codeberg_d::tool_settings::{Controls, Owner, SettingsError};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

const TOOL_BODY_LIMIT: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BrowserKey {
    project_id: String,
    chat_id: String,
    model_key: String,
    provider: String,
    model: String,
    vision: bool,
    has_vision: bool,
    headless: bool,
}

/// Shared registry of active `BrowserSupervisor` instances supporting session reuse and teardown.
#[derive(Default)]
pub(crate) struct BrowserHub {
    supervisors: Mutex<HashMap<BrowserKey, Arc<BrowserSupervisor>>>,
}

impl BrowserHub {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn get_or_create(
        &self,
        project_id: &str,
        chat_id: &str,
        model_key: &str,
        config: BrowserConfig,
    ) -> Arc<BrowserSupervisor> {
        let key = BrowserKey {
            project_id: project_id.to_owned(),
            chat_id: chat_id.to_owned(),
            model_key: model_key.to_owned(),
            provider: config.provider.clone(),
            model: config.model.clone(),
            vision: config.vision,
            has_vision: config.has_vision,
            headless: config.headless,
        };

        let mut guard = self
            .supervisors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        Arc::clone(
            guard
                .entry(key)
                .or_insert_with(|| Arc::new(BrowserSupervisor::new(config))),
        )
    }

    pub(crate) async fn shutdown_all(&self) {
        let active: Vec<Arc<BrowserSupervisor>> = {
            let mut guard = self
                .supervisors
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.drain().map(|(_, sup)| sup).collect()
        };

        for supervisor in active {
            supervisor.shutdown_all().await;
        }
    }

    pub(crate) async fn close_chat(&self, project_id: &str, chat_id: &str) {
        let active =
            self.take_matching(|key| key.project_id == project_id && key.chat_id == chat_id);

        for supervisor in active {
            supervisor.close_chat(project_id, chat_id).await;
        }
    }

    pub(crate) async fn close_project(&self, project_id: &str) {
        let active = self.take_matching(|key| key.project_id == project_id);

        for supervisor in active {
            supervisor.close_project(project_id).await;
        }
    }

    fn take_matching(
        &self,
        predicate: impl Fn(&BrowserKey) -> bool,
    ) -> Vec<Arc<BrowserSupervisor>> {
        let mut guard = self
            .supervisors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let keys: Vec<BrowserKey> = guard.keys().filter(|key| predicate(key)).cloned().collect();

        keys.into_iter()
            .filter_map(|key| guard.remove(&key))
            .collect()
    }
}

/// Tool controls adapter for standalone mode.
pub(crate) struct StandaloneControls {
    search: Option<SearchBridge>,
    browsers: Arc<BrowserHub>,
}

impl StandaloneControls {
    pub(crate) fn new(search: Option<SearchBridge>, browsers: Arc<BrowserHub>) -> Self {
        Self { search, browsers }
    }
}

impl Controls for StandaloneControls {
    async fn cancel_browsers(&self) -> Result<(), SettingsError> {
        self.browsers.shutdown_all().await;
        Ok(())
    }

    async fn search(&self, operation: Operation) -> Option<PublicStatus> {
        Some(self.search.as_ref()?.request(operation).await)
    }
}

#[derive(Clone)]
pub(crate) struct StandaloneTools {
    owner: Arc<Owner<StandaloneControls>>,
}

impl StandaloneTools {
    pub(crate) fn new(
        home: &Path,
        search: Option<SearchBridge>,
        browsers: Arc<BrowserHub>,
    ) -> Self {
        let controls = Arc::new(StandaloneControls::new(search, browsers));
        let owner = Arc::new(Owner::new(home, controls));

        Self { owner }
    }

    pub(crate) async fn environment(&self) -> BTreeMap<&'static str, String> {
        self.owner.environment().await
    }

    pub(crate) async fn handle(&self, request: Request) -> Response {
        if let Err(response) = require_same_origin(request.headers(), "tool settings") {
            return response;
        }

        let result = match *request.method() {
            Method::GET => self.owner.current().await,
            Method::PUT => {
                let change = match parse_tool_change(request).await {
                    Ok(value) => value,
                    Err(response) => return response,
                };

                self.owner.update(change).await
            }
            _ => return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed"),
        };

        match result {
            Ok(settings) => (JSON_HEADERS, Json(settings)).into_response(),
            Err(error) => {
                let (status, _, message) = error.details();
                json_status(status, json!({ "error": message }))
            }
        }
    }
}

pub(crate) async fn handle_update(
    updates: Option<&BrowserUpdates>,
    request: Request,
    host: &str,
) -> Response {
    let path = request.uri().path();

    if let Some(bridge) = updates {
        if let Some(action) = bridge.action(path) {
            let allowed = crate::web::same_origin(request.headers(), host);
            return bridge.response(action, request, allowed).await;
        }
    }

    if !crate::web::same_origin(request.headers(), host) {
        return text(
            StatusCode::FORBIDDEN,
            "Cross-origin update requests are not allowed.",
        );
    }

    let expected = if path == "/api/update" {
        Method::GET
    } else {
        Method::POST
    };

    if *request.method() != expected {
        return text(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    }

    if expected == Method::POST && !accepts_json(request.headers()) {
        return text(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "application/json required",
        );
    }

    json_ok(json!({
        "state": "unsupported",
        "current": "",
        "automatic": false,
        "message": "Start Codeberg with the codeberg command to get updates in the app.",
    }))
}

async fn parse_tool_change(request: Request) -> Result<Value, Response> {
    if !accepts_json(request.headers()) {
        return Err(text(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "application/json required",
        ));
    }

    let bytes = to_bytes(request.into_body(), TOOL_BODY_LIMIT)
        .await
        .map_err(|_| {
            json_status(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({ "error": "Tool settings request exceeds 4 KB." }),
            )
        })?;

    serde_json::from_str(&String::from_utf8_lossy(&bytes)).map_err(|_| {
        json_status(
            StatusCode::BAD_REQUEST,
            json!({ "error": "Malformed tool settings JSON." }),
        )
    })
}
