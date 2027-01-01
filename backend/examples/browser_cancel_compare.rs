//! Disposable owner for the private Node browser-cancellation replay.
#[cfg(unix)]
use codeberg_d::tool_settings::{Owner, PrivateControls};
#[cfg(unix)]
use serde_json::json;
#[cfg(unix)]
use std::{
    fs::Permissions,
    io::{self, Write},
    os::unix::fs::PermissionsExt,
    sync::Arc,
};

#[cfg(unix)]
fn rendezvous(message: &str, expected: &str) -> io::Result<()> {
    println!("{message}");
    io::stdout().flush()?;

    let mut received = String::new();
    io::stdin().read_line(&mut received)?;
    if received.trim_end() != expected {
        return Err(io::Error::other("fixture handshake failed"));
    }

    Ok(())
}

#[cfg(unix)]
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let home = tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir()?;
    let controls = Arc::new(PrivateControls::new(home.path(), None));
    let owner = Owner::new(home.path(), controls);

    owner
        .update(json!({"browserUse":true}))
        .await
        .map_err(|_| "enable failed")?;
    rendezvous(
        home.path().to_str().ok_or("invalid temporary directory")?,
        "disable",
    )?;

    let saved = owner
        .update(json!({"browserUse":false}))
        .await
        .map_err(|_| "disable failed")?;
    if saved["browserUse"] != false {
        return Err("browser still enabled".into());
    }

    rendezvous("confirmed", "done")?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    panic!("private browser cancellation requires Unix sockets");
}
