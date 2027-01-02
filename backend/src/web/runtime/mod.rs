//! Standalone Rust browser runtime owning local HTTP routes and native in-process execution.
mod bridges;
mod canvas_api;
mod cleanup_scan;
pub(crate) mod config;
mod controls;
mod extensions_api;
mod http_util;
pub(crate) mod hub;
mod hub_delete;
mod hub_project;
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
mod titling;
mod usage_api;
mod views;

#[cfg(test)]
mod runtime_audit_r2_test;
#[cfg(test)]
mod runtime_test;

pub(crate) use hub::RuntimeHub;

use crate::web::update::BrowserUpdates;
use axum::Router;
use codeberg_d::managed_search::SearchBridge;
use codeberg_d::ProjectRegistry;
use config::StandaloneEnv;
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
        _search_port: u16,
        registry: ProjectRegistry,
        daemon_app: Router,
    ) -> std::io::Result<(TcpListener, Router, Arc<RuntimeHub>)> {
        let env_cfg = StandaloneEnv::from_env(&self.home);
        let hub = RuntimeHub::new(
            self.home,
            self.port,
            registry,
            daemon_app,
            env_cfg,
            self.search_bridge,
            self.updates,
        );

        hub.start_pending_schedules().await;
        let app = router(Arc::clone(&hub), self.port);
        eprintln!("Web listening on {}", self.listener.local_addr()?);

        Ok((self.listener, app, hub))
    }
}
