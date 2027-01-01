//! Standalone browser Axum router enforcing host/origin checks and project isolation.
use super::controls::handle_update;
use super::http_util::{
    map_session_error, request_host, selected_project_header, validate_browser_request,
};
use super::hub::RuntimeHub;
use super::learning::handle_learning;
use super::models_api::{handle_commands, handle_meta, handle_models, handle_setup};
use super::projects_api::{
    handle_open_config, handle_pick_directory, handle_project_item, handle_project_retry,
    handle_project_status, handle_projects_collection, handle_source,
};
use super::resources_api::{handle_cleanup, handle_resources};
use super::runs::{handle_chat_run_route, handle_chat_submit};
use super::schedules::handle_schedules;
use super::sessions::{handle_chat_search, handle_sessions};
use super::views::{
    handle_canvas_route, handle_canvas_settings, handle_extensions, handle_theme_generate,
    handle_themes_settings, handle_usage,
};
use crate::web::{assets, text};
use axum::extract::{Request, State};
use axum::http::{header, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use std::sync::Arc;

#[derive(Clone)]
struct StandaloneState {
    hub: Arc<RuntimeHub>,
    hosts: [String; 2],
}

pub(crate) fn router(hub: Arc<RuntimeHub>, port: u16) -> Router {
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];

    Router::new()
        .fallback(dispatch)
        .with_state(StandaloneState { hub, hosts })
}

async fn dispatch(State(state): State<StandaloneState>, request: Request) -> Response {
    if let Some(rejected) = validate_browser_request(&state.hosts, &request) {
        return rejected;
    }

    let path = request.uri().path().to_owned();
    let host = request_host(request.headers()).to_owned();

    if !path.starts_with("/api/") {
        return serve_static_or_fallback(&state.hub, request, &path).await;
    }

    if matches!(
        path.as_str(),
        "/api/update" | "/api/update/check" | "/api/update/restart"
    ) {
        return handle_update(state.hub.updates.as_ref(), request, &host).await;
    }

    dispatch_api(&state.hub, request, &path).await
}

async fn dispatch_api(hub: &Arc<RuntimeHub>, request: Request, path: &str) -> Response {
    match path {
        "/api/settings/tools" => return hub.tools.handle(request).await,
        "/api/settings/themes" => return handle_themes_settings(hub, request).await,
        "/api/themes/generate" => return handle_theme_generate(hub, request).await,
        "/api/settings/usage" => return handle_usage(hub, request).await,
        "/api/settings/resources" => return handle_resources(hub, request).await,
        "/api/config/open-directory" => return handle_open_config(hub, request).await,
        "/api/projects/pick-directory" => return handle_pick_directory(hub, request).await,
        "/api/projects" => return handle_projects_collection(hub, request).await,
        "/api/setup" => return handle_setup(hub, request).await,
        "/api/commands" => return handle_commands(request).await,
        "/api/models" => return handle_models(hub, request).await,
        _ => {}
    }

    if let Some(id) = path.strip_prefix("/api/projects/") {
        if !id.is_empty() && !id.contains('/') {
            return handle_project_item(hub, request, id).await;
        }
    }

    if path == "/api/meta" {
        let selected = match selected_project_header(request.headers(), request.uri(), false) {
            Ok(val) => val,
            Err(resp) => return resp,
        };
        let learning_root = hub
            .resolve_project_id(selected.as_deref())
            .await
            .map(|id| hub.home.join("projects").join(id).join("learning"));

        return handle_meta(hub, request, learning_root).await;
    }

    dispatch_project(hub, request, path).await
}

async fn dispatch_project(hub: &Arc<RuntimeHub>, request: Request, path: &str) -> Response {
    let allow_query = path.starts_with("/api/canvas/");
    let selected = match selected_project_header(request.headers(), request.uri(), allow_query) {
        Ok(val) => val,
        Err(resp) => return resp,
    };

    let Some(project_id) = hub.resolve_project_id(selected.as_deref()).await else {
        return text(StatusCode::NOT_FOUND, "project not found");
    };

    let Some(_active_guard) = hub.track_project_request(&project_id) else {
        return text(StatusCode::CONFLICT, "project deletion in progress");
    };

    match path {
        "/api/project/status" => return handle_project_status(hub, request, &project_id).await,
        "/api/project/retry" => return handle_project_retry(hub, request, &project_id).await,
        "/api/source" => return handle_source(hub, request, &project_id).await,
        _ => {}
    }

    let ctx = match hub.project(&project_id).await {
        Ok(ctx) => ctx,
        Err(err) => return map_session_error(err),
    };

    if path == "/api/chat" {
        return handle_chat_submit(hub, &ctx, request).await;
    }

    if path.starts_with("/api/chat/") {
        return handle_chat_run_route(&ctx, request).await;
    }

    if path == "/api/sessions" || path.starts_with("/api/sessions/") {
        return handle_sessions(hub, &ctx, request).await;
    }

    if path == "/api/chat-search" {
        return handle_chat_search(&ctx, request).await;
    }

    if path == "/api/schedules" || path.starts_with("/api/schedules/") {
        return handle_schedules(&ctx, request).await;
    }

    if path == "/api/extensions" || path == "/api/extensions/skills/preview" {
        return handle_extensions(hub, &ctx, request).await;
    }

    if path == "/api/settings/canvas" {
        return handle_canvas_settings(&ctx, request).await;
    }

    if path.starts_with("/api/canvas/") {
        return handle_canvas_route(&ctx, request).await;
    }

    if path == "/api/settings/cleanup" {
        return handle_cleanup(hub, &ctx, request).await;
    }

    if path == "/api/learning" || path.starts_with("/api/learning/") {
        return handle_learning(&ctx, request).await;
    }

    text(StatusCode::NOT_FOUND, "not found")
}

async fn serve_static_or_fallback(hub: &Arc<RuntimeHub>, request: Request, path: &str) -> Response {
    if *request.method() != Method::GET {
        return text(StatusCode::NOT_FOUND, "not found");
    }

    if let Some(root) = hub.env.web_root.clone() {
        if let Some(response) = assets::serve(root, path).await {
            return response;
        }
    }

    let html = "<!doctype html><html><head><meta charset=\"utf-8\"><title>Codeberg</title></head><body><div id=\"root\">Codeberg</div></body></html>";
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        html,
    )
        .into_response()
}
