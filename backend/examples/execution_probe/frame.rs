use serde::de::DeserializeOwned;
use serde_json::Value;
use std::io;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const MAX_BYTES: usize = 64 * 1024;

pub async fn read<T: DeserializeOwned>(input: &mut (impl AsyncBufRead + Unpin)) -> io::Result<T> {
    let mut line = Vec::new();
    let mut bounded = input.take(MAX_BYTES as u64 + 1);
    bounded.read_until(b'\n', &mut line).await?;

    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid execution frame");
    if line.pop() != Some(b'\n') {
        return Err(invalid());
    }

    serde_json::from_slice(&line).map_err(|_| invalid())
}

pub async fn send(output: &mut (impl AsyncWrite + Unpin), command: Value) -> io::Result<()> {
    let mut line = serde_json::to_vec(&command)?;
    if line.len() > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "execution command too large",
        ));
    }

    line.push(b'\n');
    output.write_all(&line).await?;
    output.flush().await
}
