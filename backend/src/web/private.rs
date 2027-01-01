//! Bind agent-only services separately from both TCP routers.
use super::{
    tools::BrowserTools,
    update::{Access, BrowserUpdates},
    writer,
};
use axum::Router;
use codeberg_d::managed_search::SearchBridge;
use codeberg_d::tool_settings::{private_router, Owner, PrivateControls};
use codeberg_d::update_bridge::UpdateBridge;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UnixListener;
use tokio::sync::{oneshot, watch};
use tokio::time::timeout;

pub(crate) struct Listener {
    socket: UnixListener,
    app: Router,
}

impl Listener {
    pub(super) fn models(directory: &Path, home: &Path) -> std::io::Result<Self> {
        Ok(Self {
            socket: UnixListener::bind(directory.join("m.sock"))?,
            app: writer::router(home),
        })
    }

    pub(super) async fn tools(
        directory: &Path,
        home: &Path,
        mutations: bool,
    ) -> crate::Result<(Self, BrowserTools)> {
        let search = receive(SearchBridge::read, "search").await?;
        let controls = Arc::new(PrivateControls::new(directory, Some(search)));
        let owner = Arc::new(Owner::new(home, controls));

        let listener = Self {
            socket: UnixListener::bind(directory.join("t.sock"))?,
            app: private_router(owner.clone()),
        };

        Ok((listener, BrowserTools::new(owner, mutations)))
    }
}

pub(crate) async fn serve(
    endpoint: Option<Listener>,
    mut stopped: watch::Receiver<()>,
) -> std::io::Result<()> {
    if let Some(listener) = endpoint {
        axum::serve(listener.socket, listener.app)
            .with_graceful_shutdown(async move {
                let _ = stopped.changed().await;
            })
            .await?;
    }

    Ok(())
}

pub(super) async fn updates(access: Access) -> crate::Result<BrowserUpdates> {
    let bridge = receive(UpdateBridge::read, "update").await?;
    Ok(BrowserUpdates::new(bridge, access))
}

// A stalled stdin must not hold Tokio shutdown after the startup deadline.
async fn receive<T: Send + 'static>(
    decode: impl FnOnce(std::io::Stdin) -> Result<T, &'static str> + Send + 'static,
    name: &str,
) -> crate::Result<T> {
    let (sender, receiver) = oneshot::channel();
    std::thread::Builder::new().spawn(move || {
        let _ = sender.send(decode(std::io::stdin()));
    })?;

    let bridge = timeout(Duration::from_secs(5), receiver)
        .await
        .map_err(|_| format!("{name} handoff timed out"))?
        .map_err(|_| format!("{name} handoff interrupted"))??;

    Ok(bridge)
}
