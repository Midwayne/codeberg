#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--capabilities")) {
        println!(
            "{}",
            serde_json::json!({"onnx": cfg!(feature="onnx"),"backend":"rust"})
        );
        return Ok(());
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--export-chunks")) {
        let mut args = std::env::args_os().skip(2);
        let name = args
            .next()
            .and_then(|x| x.into_string().ok())
            .ok_or("missing repository name")?;
        let root = args.next().ok_or("missing root")?;
        codeberg_d::export_chunks(name, root.into())?;
        return Ok(());
    }
    let port: u16 = std::env::var("CODEBERG_HTTP_PORT")
        .unwrap_or_else(|_| "8080".into())
        .parse()?;
    let worker = codeberg_d::WorkerConfig::from_env()?;
    let roots = std::env::var("CODEBERG_ROOTS").unwrap_or_default();
    let home = match std::env::var_os("CODEBERG_HOME") {
        Some(path) => std::path::PathBuf::from(path),
        None => std::path::PathBuf::from(std::env::var("HOME")?).join(".codeberg"),
    };
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let app = codeberg_d::startup(&home, &roots, worker)?;
    let app = codeberg_d::monitor(app, &home)?;

    eprintln!("Listening on {}", listener.local_addr()?);
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            #[cfg(unix)]
            {
                use tokio::signal::unix::{signal, SignalKind};
                let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
                tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
            }
            #[cfg(not(unix))]
            let _ = tokio::signal::ctrl_c().await;

            codeberg_d::shutdown_workers();
        })
        .await?;
    Ok(())
}
