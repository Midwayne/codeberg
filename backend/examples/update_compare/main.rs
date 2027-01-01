//! Compare a synthetic reply or read status from a disposable test bridge.
use codeberg_d::update_bridge::{project, UpdateBridge};
use std::io;

const FIXTURE_VALUES: [&str; 2] = ["synthetic-control-marker", "http://127.0.0.1:1"];

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mode = std::env::args_os().nth(1);
    let response = match mode.as_deref() {
        None => {
            let reply = serde_json::from_reader(io::stdin().lock())?;
            project(reply, &FIXTURE_VALUES)
        }
        Some(flag) if flag == "--handoff" => {
            UpdateBridge::read(io::stdin().lock())?;
            println!("accepted");
            return Ok(());
        }
        Some(flag) if flag == "--status" => {
            let bridge = UpdateBridge::read(io::stdin().lock())?;
            bridge.status().await
        }
        _ => return Err("unsupported comparison mode".into()),
    };

    serde_json::to_writer(io::stdout().lock(), &response)?;
    Ok(())
}
