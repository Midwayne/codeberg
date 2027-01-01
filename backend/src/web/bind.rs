use super::update::BrowserUpdates;
use crate::Result;
use codeberg_d::managed_search::SearchBridge;
use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::timeout;

const DEFAULT_WEB_PORT: u16 = 48088;

/// Binds `127.0.0.1:PORT` directly for standalone mode with zero private web socket.
pub async fn bind_standalone(
    args: impl Iterator<Item = OsString>,
    home: &Path,
) -> Result<super::runtime::StandaloneBinding> {
    let env_port = env::var("CODEBERG_WEB_PORT").ok();
    let (port, paired_controls) = parse_standalone_args(args, env_port.as_deref())?;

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

fn parse_standalone_args(
    args: impl Iterator<Item = OsString>,
    env_port: Option<&str>,
) -> Result<(u16, bool)> {
    let mut args = args.peekable();
    let positional = match args.peek() {
        Some(first) if !first.to_str().is_some_and(|text| text.starts_with("--")) => {
            let raw = args
                .next()
                .and_then(|arg| arg.into_string().ok())
                .ok_or("invalid standalone web port")?;
            Some(raw)
        }
        _ => None,
    };

    let port: u16 = match positional {
        Some(raw) => raw.parse()?,
        None => resolve_env_web_port(env_port)?,
    };

    let mut paired_controls = false;
    for flag in args {
        match flag.to_str() {
            Some("--paired-controls-v1") if !paired_controls => paired_controls = true,
            _ => return Err("unexpected standalone web option".into()),
        }
    }

    Ok((port, paired_controls))
}

fn resolve_env_web_port(env_port: Option<&str>) -> Result<u16> {
    match env_port.map(str::trim) {
        None | Some("") => Ok(DEFAULT_WEB_PORT),
        Some(raw) => Ok(raw.parse()?),
    }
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

#[cfg(test)]
mod tests {
    use super::{parse_standalone_args, DEFAULT_WEB_PORT};
    use std::ffi::OsString;

    fn os_args(items: &[&str]) -> impl Iterator<Item = OsString> {
        items
            .iter()
            .map(|item| OsString::from(*item))
            .collect::<Vec<_>>()
            .into_iter()
    }

    #[test]
    fn positional_port_takes_precedence_over_env() {
        let (port, paired) = parse_standalone_args(os_args(&["49001"]), Some("49002")).unwrap();
        assert_eq!(port, 49001);
        assert!(!paired);

        let (port, paired) =
            parse_standalone_args(os_args(&["49001", "--paired-controls-v1"]), Some("49002"))
                .unwrap();
        assert_eq!(port, 49001);
        assert!(paired);
    }

    #[test]
    fn omitted_positional_port_falls_back_to_env_then_default() {
        let (port, paired) = parse_standalone_args(os_args(&[]), Some("49123")).unwrap();
        assert_eq!(port, 49123);
        assert!(!paired);

        let (port, paired) =
            parse_standalone_args(os_args(&["--paired-controls-v1"]), Some("49124")).unwrap();
        assert_eq!(port, 49124);
        assert!(paired);

        let (port, paired) = parse_standalone_args(os_args(&[]), None).unwrap();
        assert_eq!(port, DEFAULT_WEB_PORT);
        assert!(!paired);

        let (port, paired) = parse_standalone_args(os_args(&[]), Some("   ")).unwrap();
        assert_eq!(port, DEFAULT_WEB_PORT);
        assert!(!paired);
    }

    #[test]
    fn rejects_invalid_port_and_unknown_options() {
        assert!(parse_standalone_args(os_args(&["notaport"]), Some("49123")).is_err());
        assert!(parse_standalone_args(os_args(&[]), Some("notaport")).is_err());
        assert!(parse_standalone_args(os_args(&["49001", "--bogus"]), None).is_err());
        assert!(parse_standalone_args(os_args(&["--bogus"]), None).is_err());
    }
}
