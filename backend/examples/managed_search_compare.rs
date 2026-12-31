//! Compare synthetic replies or read from a disposable managed search bridge.
use codeberg_d::managed_search::{project, SearchReader};
use codeberg_d::ControlReply;
use serde::Deserialize;
use std::io;

const PRIVATE: [&str; 4] = [
    "http://127.0.0.1:40000",
    "http://127.0.0.1:40001",
    "synthetic-search-token",
    "synthetic-update-token",
];

#[derive(Deserialize)]
struct Fixture {
    enabled: bool,
    #[serde(flatten)]
    reply: ControlReply,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let status = match std::env::args_os().nth(1) {
        Some(flag) if flag == "--handoff" => {
            SearchReader::read(io::stdin().lock())?;
            println!("accepted");
            return Ok(());
        }
        Some(flag) if flag == "--status" => {
            let reader = SearchReader::read(io::stdin().lock())?;
            reader.status(true).await
        }
        Some(_) => return Err("unsupported comparison mode".into()),
        None => {
            let input: Fixture = serde_json::from_reader(io::stdin().lock())?;
            project(input.reply, input.enabled, &PRIVATE)
        }
    };

    serde_json::to_writer(io::stdout().lock(), &status)?;
    Ok(())
}
