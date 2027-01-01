#[cfg(unix)]
mod web;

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
                "web_socket": u8::from(cfg!(unix)),
                "web_tools_mutations": u8::from(cfg!(unix)),
                "web_tools_reader": u8::from(cfg!(unix)),
                "web_tools_owner": u8::from(cfg!(unix)),
                "web_paired_updates": u8::from(cfg!(unix)),
                "web_update_restart": u8::from(cfg!(unix)),
                "web_update_check": u8::from(cfg!(unix)),
                "web_update_status": u8::from(cfg!(unix)),
                "web_commands": u8::from(cfg!(unix)),
                "web_source_reader": u8::from(cfg!(unix)),
                "web_projects": u8::from(cfg!(unix)),
                "web_empty_setup": u8::from(cfg!(unix)),
                "web_catalog": u8::from(cfg!(unix)),
                "web_model_writer": u8::from(cfg!(unix)),
                "web_standalone": u8::from(cfg!(unix)),
            });

            println!("{capabilities}");
            Ok(())
        }
        Some("--export-chunks") => export(args),
        #[cfg(unix)]
        Some("--web-socket-v1") => {
            let home = codeberg_home()?;
            let browser = web::bind(args, &home).await?;

            serve(Some(WebMode::Socket(browser)), home).await
        }
        #[cfg(unix)]
        Some("--web-standalone-v1") => {
            let home = codeberg_home()?;
            let binding = web::bind_standalone(args, &home).await?;

            serve(Some(WebMode::Standalone(binding)), home).await
        }
        _ => serve(None, codeberg_home()?).await,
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

enum WebMode {
    #[cfg(unix)]
    Socket(Browser),
    #[cfg(unix)]
    Standalone(web::runtime::StandaloneBinding),
}

#[cfg_attr(not(unix), allow(dead_code))]
struct Browser {
    listener: TcpListener,
    router: axum::Router,
    local_projects: bool,
    #[cfg(unix)]
    writer: Option<web::private::Listener>,
    #[cfg(unix)]
    tools: Option<web::private::Listener>,
}

fn codeberg_home() -> Result<PathBuf> {
    Ok(match env::var_os("CODEBERG_HOME") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var("HOME")?).join(".codeberg"),
    })
}

async fn serve(browser: Option<WebMode>, home: PathBuf) -> Result<()> {
    let worker = codeberg_d::WorkerConfig::from_env()?;
    let roots = env::var("CODEBERG_ROOTS").unwrap_or_default();

    let listener = TcpListener::bind(("127.0.0.1", port()?)).await?;
    let search_port = listener.local_addr()?.port();
    let (app, registry) = codeberg_d::startup_with_registry(&home, &roots, worker)?;
    let app = codeberg_d::monitor(app, &home)?;

    #[cfg(unix)]
    let (prepared_web, standalone_hub) = match browser {
        None => (None, None),
        Some(WebMode::Socket(socket_browser)) => (Some(PreparedWeb::Socket(socket_browser)), None),
        Some(WebMode::Standalone(binding)) => {
            let (web_listener, router, hub) = binding
                .start(search_port, registry.clone(), app.clone())
                .await?;

            (
                Some(PreparedWeb::Standalone(web_listener, router)),
                Some(hub),
            )
        }
    };

    #[cfg(not(unix))]
    let _ = (browser, search_port);

    eprintln!("Listening on {}", listener.local_addr()?);

    let (stop, stopped) = tokio::sync::watch::channel(());
    let servers = async {
        let search = run(listener, app, stopped.clone());
        let web = async {
            #[cfg(unix)]
            if let Some(mode) = prepared_web {
                match mode {
                    PreparedWeb::Socket(browser) => {
                        let router = if browser.local_projects {
                            browser.router.layer(axum::Extension(registry))
                        } else {
                            browser.router
                        };

                        let listener = run(browser.listener, router, stopped.clone());
                        tokio::try_join!(
                            listener,
                            web::private::serve(browser.writer, stopped.clone()),
                            web::private::serve(browser.tools, stopped)
                        )?;
                    }
                    PreparedWeb::Standalone(web_listener, router) => {
                        run(web_listener, router, stopped).await?;
                    }
                }
            }

            Ok::<(), std::io::Error>(())
        };

        tokio::try_join!(search, web)
    };

    let deadline = async {
        signal().await;
        drop(stop);
        tokio::time::sleep(SHUTDOWN_DEADLINE).await;
    };

    tokio::select! {
        result = servers => { result?; },
        () = deadline => eprintln!("Requests still running after shutdown; exiting"),
    }

    #[cfg(unix)]
    if let Some(hub) = standalone_hub {
        let _ = tokio::time::timeout(Duration::from_secs(6), hub.shutdown()).await;
    }

    codeberg_d::shutdown_workers();
    Ok(())
}

#[cfg(unix)]
enum PreparedWeb {
    Socket(Browser),
    Standalone(TcpListener, axum::Router),
}

async fn run(
    listener: TcpListener,
    router: axum::Router,
    mut stopped: tokio::sync::watch::Receiver<()>,
) -> std::io::Result<()> {
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            let _ = stopped.changed().await;
        })
        .await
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
