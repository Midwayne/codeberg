#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port: u16 = std::env::var("CODEBERG_HTTP_PORT")
        .unwrap_or_else(|_| "8080".into())
        .parse()?;
    let worker = codeberg_d::WorkerConfig::from_env()?;
    let roots = std::env::var("CODEBERG_ROOTS").unwrap_or_default();
    let home = match std::env::var_os("CODEBERG_HOME") {
        Some(path) => std::path::PathBuf::from(path),
        None => std::path::PathBuf::from(std::env::var("HOME")?).join(".codeberg"),
    };
    let app = if roots.is_empty() {
        codeberg_d::catalog(&home, worker)?
    } else {
        codeberg_d::with_worker(&roots, worker)?
    };
    let app = codeberg_d::monitor(app, &home)?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    eprintln!("Listening on {}", listener.local_addr()?);
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
