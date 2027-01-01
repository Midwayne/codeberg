use super::update::BrowserUpdates;
use crate::Result;
use codeberg_d::managed_search::SearchBridge;
use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::timeout;

/// Binds `127.0.0.1:PORT` directly for standalone mode with zero private web socket.
pub async fn bind_standalone(
    mut args: impl Iterator<Item = OsString>,
    home: &Path,
) -> Result<super::runtime::StandaloneBinding> {
    let port: u16 = args
        .next()
        .and_then(|arg| arg.into_string().ok())
        .ok_or("missing standalone web port")?
        .parse()?;

    let mut paired_controls = false;
    for flag in args {
        match flag.to_str() {
            Some("--paired-controls-v1") if !paired_controls => paired_controls = true,
            _ => return Err("unexpected standalone web option".into()),
        }
    }

    let (search_bridge, updates) = if paired_controls {
        let (search, updates) = receive_paired_controls().await?;
        (Some(search), Some(updates))
    } else {
        (None, None)
    };

    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let bound_port = listener.local_addr()?.port();

    Ok(super::runtime::StandaloneBinding {
        listener,
        port: bound_port,
        home: home.to_owned(),
        search_bridge,
        updates,
    })
}

// A stalled stdin must not hold Tokio shutdown after the startup deadline.
async fn receive_paired_controls() -> Result<(SearchBridge, BrowserUpdates)> {
    let (sender, receiver) = oneshot::channel();
    std::thread::Builder::new().spawn(move || {
        let _ = sender.send(SearchBridge::read(std::io::stdin()));
    })?;

    let search = timeout(Duration::from_secs(5), receiver)
        .await
        .map_err(|_| "search handoff timed out".to_owned())?
        .map_err(|_| "search handoff interrupted".to_owned())??;

    let updates = BrowserUpdates::new(search.updates());
    Ok((search, updates))
}
