//! Standalone Rust browser runtime owning local HTTP routes and lazy Node execution.
mod bridges;
mod canvas_api;
mod cleanup_scan;
pub(crate) mod config;
mod controls;
mod execution_bridge;
mod extensions_api;
mod http_util;
pub(crate) mod hub;
mod hub_delete;
mod learning;
mod learning_evals;
mod learning_feedback;
mod learning_knowledge;
mod learning_review;
mod learning_settings;
mod models_api;
mod models_write;
mod models_yaml;
mod project_ops;
mod projects_api;
mod resources_api;
pub(crate) mod router;
mod runs;
mod schedule_bridge;
mod schedules;
mod session_bridge;
mod session_extras;
mod sessions;
mod sse;
mod themes_api;
mod usage_api;
mod views;
mod yaml_parser;

#[cfg(test)]
mod runtime_test;

pub(crate) use hub::RuntimeHub;

use crate::web::update::BrowserUpdates;
use axum::Router;
use codeberg_d::managed_search::SearchBridge;
use codeberg_d::ProjectRegistry;
use config::{resolve_daemon_url, StandaloneEnv};
use router::router;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;

/// Bound standalone listener ready to be paired with the daemon search router and registry.
pub(crate) struct StandaloneBinding {
    pub(in crate::web) listener: TcpListener,
    pub(in crate::web) port: u16,
    pub(in crate::web) home: PathBuf,
    pub(in crate::web) search_bridge: Option<SearchBridge>,
    pub(in crate::web) updates: Option<BrowserUpdates>,
}

impl StandaloneBinding {
    pub(crate) async fn start(
        self,
        search_port: u16,
        registry: ProjectRegistry,
        daemon_app: Router,
    ) -> std::io::Result<(TcpListener, Router, Arc<RuntimeHub>)> {
        let daemon_url = resolve_daemon_url(search_port);
        let (env_cfg, exec_cfg) = StandaloneEnv::from_env(&self.home, daemon_url.clone());
        let hub = RuntimeHub::new(
            self.home,
            daemon_url,
            registry,
            daemon_app,
            env_cfg,
            exec_cfg,
            self.search_bridge,
            self.updates,
        );

        hub.start_pending_schedules().await;
        let app = router(Arc::clone(&hub), self.port);
        eprintln!("Web listening on {}", self.listener.local_addr()?);

        Ok((self.listener, app, hub))
    }
}
