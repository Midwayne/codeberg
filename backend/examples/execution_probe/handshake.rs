use serde::Deserialize;
use std::io;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt};
use tokio::time::{timeout, Duration};

const MAX_BYTES: u64 = 64 * 1024;

#[derive(Deserialize)]
struct Greeting {
    version: u32,
    #[serde(rename = "type")]
    kind: String,
}

pub async fn ready(input: &mut (impl AsyncBufRead + Unpin), deadline: Duration) -> io::Result<()> {
    let mut line = Vec::new();
    let mut bounded = input.take(MAX_BYTES + 1);

    timeout(deadline, bounded.read_until(b'\n', &mut line))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "execution startup timed out"))??;

    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid execution handshake");
    if line.pop() != Some(b'\n') {
        return Err(invalid());
    }

    let greeting: Greeting = serde_json::from_slice(&line).map_err(|_| invalid())?;
    if greeting.version != 1 || greeting.kind != "ready" {
        return Err(invalid());
    }

    Ok(())
}
