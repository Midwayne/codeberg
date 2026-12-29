use super::handshake::ready;
use std::io::ErrorKind;
use tokio::io::{duplex, AsyncWriteExt, BufReader};
use tokio::time::Duration;

const LIMIT: Duration = Duration::from_secs(1);

#[tokio::test]
async fn requires_one_complete_ready_frame_for_this_version() {
    let mut stream = &b"{\"version\":1,\"type\":\"ready\"}\nnext\n"[..];
    ready(&mut stream, LIMIT).await.unwrap();
    assert_eq!(stream, b"next\n");

    for bytes in [
        "{\"version\":2,\"type\":\"ready\"}\n",
        "{\"version\":1,\"type\":\"ready\"}",
        "{\"version\":1,\"type\":\"event\"}\n",
        "private malformed data\n",
    ] {
        let error = ready(&mut bytes.as_bytes(), LIMIT).await.unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(!error.to_string().contains("private"));
    }
}

#[tokio::test]
async fn rejects_oversized_unterminated_input_without_waiting_for_eof() {
    let (mut writer, reader) = duplex(65537);
    writer.write_all(&vec![b' '; 65537]).await.unwrap();

    let error = ready(&mut BufReader::new(reader), LIMIT).await.unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
}

#[tokio::test]
async fn stalled_startup_has_a_deadline() {
    let (_writer, reader) = duplex(16);
    let error = ready(&mut BufReader::new(reader), Duration::from_millis(10))
        .await
        .unwrap_err();

    assert_eq!(error.kind(), ErrorKind::TimedOut);
}
