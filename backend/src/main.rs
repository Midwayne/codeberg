mod agent;

use serde_json::json;
use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;
use tokio::net::TcpListener;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

// In-flight requests get this long to finish after a shutdown signal.
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(10);

fn main() -> Result<()> {
    if env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--agent-worker")) {
        return agent::run();
    }
    start()
}

#[tokio::main]
async fn start() -> Result<()> {
    let mut args = env::args_os().skip(1);

    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--capabilities") => {
            let capabilities = json!({
                "onnx": codeberg_d::onnx_available(),
                "backend": "rust",
                "agent_worker": 1,
            });

            println!("{capabilities}");
            Ok(())
        }
        Some("--export-chunks") => export(args),
        _ => serve().await,
    }
}

fn export(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let name = args
        .next()
        .and_then(|arg| arg.into_string().ok())
        .ok_or("missing repository name")?;
    let root = args.next().ok_or("missing root")?;

    codeberg_d::export_chunks(name, root.into())?;
    Ok(())
}

fn port() -> Result<u16> {
    match env::var("CODEBERG_HTTP_PORT").unwrap_or_default().trim() {
        "" => Ok(8080),
        value => Ok(value.parse()?),
    }
}

async fn serve() -> Result<()> {
    let worker = codeberg_d::WorkerConfig::from_env()?;
    let roots = env::var("CODEBERG_ROOTS").unwrap_or_default();
    let home = match env::var_os("CODEBERG_HOME") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var("HOME")?).join(".codeberg"),
    };

    let listener = TcpListener::bind(("127.0.0.1", port()?)).await?;
    let app = codeberg_d::startup(&home, &roots, worker)?;
    let app = codeberg_d::monitor(app, &home)?;

    eprintln!("Listening on {}", listener.local_addr()?);

    let (stopping, stopped) = tokio::sync::oneshot::channel();
    let server = axum::serve(listener, app).with_graceful_shutdown(async {
        signal().await;
        let _ = stopping.send(());
    });

    // Long requests must not keep a stopped daemon alive indefinitely.
    let deadline = async {
        if stopped.await.is_ok() {
            tokio::time::sleep(SHUTDOWN_DEADLINE).await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    tokio::select! {
        result = server => result?,
        () = deadline => eprintln!("Requests still running after shutdown; exiting"),
    }

    codeberg_d::shutdown_workers();
    Ok(())
}

async fn signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};

        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = term.recv() => {},
            _ = tokio::signal::ctrl_c() => {},
        }
    }

    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;

    codeberg_d::shutdown_workers();
}
