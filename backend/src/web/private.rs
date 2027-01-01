//! Bind agent-only services separately from both TCP routers.
use super::update::{Access, BrowserUpdates};
#[cfg(unix)]
use super::{tools::BrowserTools, writer};
#[cfg(unix)]
use axum::Router;
use codeberg_d::managed_search::SearchBridge;
#[cfg(unix)]
use codeberg_d::tool_settings::{private_router, Owner, PrivateControls};
use codeberg_d::update_bridge::UpdateBridge;
#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use std::sync::Arc;
use std::time::Duration;
#[cfg(unix)]
use tokio::net::UnixListener;
use tokio::sync::oneshot;
#[cfg(unix)]
use tokio::sync::watch;
use tokio::time::timeout;

#[cfg(unix)]
pub(crate) struct Listener {
    socket: UnixListener,
    app: Router,
}

#[cfg(unix)]
impl Listener {
    pub(super) fn models(directory: &Path, home: &Path) -> std::io::Result<Self> {
        Ok(Self {
            socket: UnixListener::bind(directory.join("m.sock"))?,
            app: writer::router(home),
        })
    }

    pub(super) fn tools(
        directory: &Path,
        home: &Path,
        search: SearchBridge,
        mutations: bool,
    ) -> crate::Result<(Self, BrowserTools)> {
        let controls = Arc::new(PrivateControls::new(directory, Some(search)));
        let owner = Arc::new(Owner::new(home, controls));

        let listener = Self {
            socket: UnixListener::bind(directory.join("t.sock"))?,
            app: private_router(owner.clone()),
        };

        Ok((listener, BrowserTools::new(owner, mutations)))
    }
}

#[cfg(unix)]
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

/// Read exactly one handoff, even when both browser routes are enabled.
pub(super) async fn controls(
    delegated: bool,
    access: Option<Access>,
) -> crate::Result<(Option<SearchBridge>, Option<BrowserUpdates>)> {
    if delegated {
        let search = receive(SearchBridge::read, "search").await?;
        let updates = access.map(|mode| BrowserUpdates::new(search.updates(), mode));
        return Ok((Some(search), updates));
    }

    if let Some(mode) = access {
        let bridge = receive(UpdateBridge::read, "update").await?;
        return Ok((None, Some(BrowserUpdates::new(bridge, mode))));
    }

    Ok((None, None))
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
