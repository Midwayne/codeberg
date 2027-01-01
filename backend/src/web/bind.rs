#[cfg(unix)]
use super::{commands::Commands, models, router, setup, source::SourceReader};
use super::{private, update::Access};
#[cfg(unix)]
use crate::Browser;
use crate::Result;
use std::ffi::OsString;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use tokio::net::TcpListener;

#[cfg(unix)]
#[derive(PartialEq, Eq)]
enum ToolsMode {
    Local,
    Delegated,
    Read,
    ReadWrite,
}

#[cfg(unix)]
pub async fn bind(mut args: impl Iterator<Item = OsString>, home: &Path) -> Result<Browser> {
    let path = PathBuf::from(args.next().ok_or("missing private web socket")?);
    let port: u16 = args
        .next()
        .and_then(|arg| arg.into_string().ok())
        .ok_or("missing web port")?
        .parse()?;

    let local_projects = match args.next() {
        None => false,
        Some(flag) if flag == "--local-projects-v1" => true,
        Some(_) => return Err("unexpected web listener option".into()),
    };

    let mut empty_setup = false;
    let mut catalog = false;
    let mut write = false;
    let mut source = false;
    let mut commands = None;
    let mut updates = None;
    let mut mode = ToolsMode::Local;

    while let Some(flag) = args.next() {
        match flag.to_str() {
            Some("--empty-setup-v1") if local_projects && !empty_setup => empty_setup = true,
            Some("--model-catalog-v1") if local_projects && !catalog => catalog = true,
            Some("--update-status-v1")
                if local_projects && updates.is_none() && mode == ToolsMode::Local =>
            {
                updates = Some(Access::Status)
            }
            Some("--paired-updates-v1") if updates.is_none() && mode == ToolsMode::ReadWrite => {
                updates = Some(Access::Status)
            }
            Some("--update-check-v1") if updates == Some(Access::Status) => {
                updates = Some(Access::Check)
            }
            Some("--update-restart-v1") if updates == Some(Access::Check) => {
                updates = Some(Access::Restart)
            }
            Some("--tools-owner-v1") if write && updates.is_none() && mode == ToolsMode::Local => {
                mode = ToolsMode::Delegated
            }
            Some("--tools-reader-v1") if mode == ToolsMode::Delegated => mode = ToolsMode::Read,
            Some("--tools-mutations-v1") if mode == ToolsMode::Read => mode = ToolsMode::ReadWrite,
            Some("--command-catalog-v1") if local_projects && commands.is_none() => {
                let digest = args.next().ok_or("missing command catalog digest")?;
                commands = Some(Commands::digest(digest)?);
            }
            Some("--source-reader-v1") if local_projects && !source => source = true,
            Some("--model-writer-v1") if catalog && !write => write = true,
            _ => return Err("unexpected setup option".into()),
        }
    }

    if port == 0 {
        return Err("expected --web-socket-v1 PATH PORT with a nonzero web port".into());
    }

    let parent = path.parent().ok_or("missing private directory")?;
    let info = parent.symlink_metadata()?;
    if !path.is_absolute()
        || path.as_os_str().len() > 103
        || !info.is_dir()
        || info.uid() != rustix::process::geteuid().as_raw()
        || info.mode() & 0o077 != 0
    {
        return Err("use a short absolute socket path in a private directory".into());
    }

    let delegated = mode != ToolsMode::Local;
    if (write && path.ends_with("m.sock"))
        || (delegated && (path.ends_with("t.sock") || path.ends_with("c.sock")))
    {
        return Err("private web and settings sockets must be distinct".into());
    }

    let (search, control) = private::controls(delegated, updates).await?;
    let (tools, browser_tools) = if let Some(search) = search {
        let mutations = mode == ToolsMode::ReadWrite;
        let (listener, handler) = private::Listener::tools(parent, home, search, mutations)?;
        (
            Some(listener),
            (mode != ToolsMode::Delegated).then_some(handler),
        )
    } else {
        (None, None)
    };

    let listener = TcpListener::bind(("127.0.0.1", port)).await?;

    let root = std::env::var_os("CODEBERG_WEB_ROOT")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);

    let writer = write
        .then(|| private::Listener::models(parent, home))
        .transpose()?;
    let snapshot = parent.join("models-v1.json");
    let commands = commands.and_then(|digest| Commands::load(parent, &digest));

    let mut router = router(path, port, root);
    if catalog {
        router = router.layer(axum::Extension(models::CatalogFiles {
            home: home.to_owned(),
            snapshot,
        }));
    }

    if let Some(reader) = control {
        router = router.layer(axum::Extension(reader));
    }

    if let Some(handler) = browser_tools {
        router = router.layer(axum::Extension(handler));
    }

    if let Some(catalog) = commands {
        router = router.layer(axum::Extension(catalog));
    }

    if source {
        router = router.layer(axum::Extension(SourceReader));
    }

    if empty_setup {
        router = router.layer(axum::Extension(setup::EmptySetup(home.to_owned())));
    }

    Ok(Browser {
        listener,
        router,
        local_projects,
        writer,
        tools,
    })
}

/// Binds `127.0.0.1:PORT` directly for standalone mode with zero web.sock and zero eager Node.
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
        private::controls(true, Some(Access::Restart)).await?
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
