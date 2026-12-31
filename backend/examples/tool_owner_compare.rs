//! Serve a single disposable Tools owner until the comparison process closes stdin.
#[cfg(unix)]
use codeberg_d::tool_settings::{private_router, Owner, PrivateControls};
#[cfg(unix)]
use std::{
    fs::Permissions,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    sync::Arc,
};
#[cfg(unix)]
use tokio::net::UnixListener;

#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let home = tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir()?;
    let controls = Arc::new(PrivateControls::new(home.path(), None));
    let owner = Arc::new(Owner::new(home.path(), controls));
    let listener = UnixListener::bind(home.path().join("t.sock"))?;

    println!("{}", home.path().display());
    io::stdout().flush()?;

    axum::serve(listener, private_router(owner))
        .with_graceful_shutdown(async {
            let _ = tokio::task::spawn_blocking(|| io::stdin().read_line(&mut String::new())).await;
        })
        .await
}

#[cfg(not(unix))]
fn main() {
    panic!("private Tools replay requires Unix sockets");
}
