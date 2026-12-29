use crate::frame;
use serde::Deserialize;
use std::io;
use tokio::io::AsyncBufRead;
use tokio::time::{timeout, Duration};

#[derive(Deserialize)]
struct Greeting {
    version: u32,
    #[serde(rename = "type")]
    kind: String,
}

pub async fn ready(input: &mut (impl AsyncBufRead + Unpin), deadline: Duration) -> io::Result<()> {
    let greeting: Greeting = timeout(deadline, frame::read(input))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "execution startup timed out"))??;

    if greeting.version != 1 || greeting.kind != "ready" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid execution handshake",
        ));
    }

    Ok(())
}
