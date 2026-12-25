use serde_json::json;
use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use tokio::net::TcpListener;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);

    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("--capabilities") => {
            let capabilities = json!({
                "onnx": cfg!(feature = "onnx"),
                "backend": "rust",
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

async fn serve() -> Result<()> {
    let port: u16 = env::var("CODEBERG_HTTP_PORT")
        .unwrap_or_else(|_| "8080".into())
        .parse()?;
    let worker = codeberg_d::WorkerConfig::from_env()?;
    let roots = env::var("CODEBERG_ROOTS").unwrap_or_default();
    let home = match env::var_os("CODEBERG_HOME") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var("HOME")?).join(".codeberg"),
    };

    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let app = codeberg_d::startup(&home, &roots, worker)?;
    let app = codeberg_d::monitor(app, &home)?;

    eprintln!("Listening on {}", listener.local_addr()?);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown())
        .await?;

    Ok(())
}

async fn shutdown() {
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
