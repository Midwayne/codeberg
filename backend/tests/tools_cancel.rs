#![cfg(unix)]

use codeberg_d::tool_settings::{Owner, PrivateControls, SettingsError};
use serde_json::{json, Value};
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::time::timeout;

async fn receive(listener: &UnixListener) -> UnixStream {
    let (stream, _) = timeout(Duration::from_secs(2), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    assert_eq!(line, "POST /cancel HTTP/1.1\r\n");

    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let header = line.to_ascii_lowercase();
        assert!(matches!(
            header.as_str(),
            "host: localhost\r\n" | "content-length: 0\r\n"
        ));
    }

    assert!(reader.buffer().is_empty());
    reader.into_inner()
}

#[tokio::test]
async fn lost_browser_acknowledgement_leaves_the_switch_off_and_allows_explicit_retry() {
    let home = tempfile::tempdir().unwrap();
    let socket = home.path().join("c.sock");
    let controls = Arc::new(PrivateControls::new(home.path(), None));
    let owner = Arc::new(Owner::new(home.path(), controls));
    owner.update(json!({"browserUse":true})).await.unwrap();

    let listener = UnixListener::bind(&socket).unwrap();
    let disable = || {
        let owner = owner.clone();
        tokio::spawn(async move { owner.update(json!({"browserUse":false})).await })
    };

    let first = disable();
    let peer = receive(&listener).await;
    let bytes = fs::read(home.path().join("tool-settings.json")).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap()["browserUse"],
        false
    );

    let queued = owner.current();
    tokio::pin!(queued);
    assert!(timeout(Duration::from_millis(100), &mut queued)
        .await
        .is_err());
    drop(peer);
    assert!(matches!(
        first.await.unwrap(),
        Err(SettingsError::CancellationUnconfirmed)
    ));
    assert_eq!(queued.await.unwrap()["browserUse"], false);

    let retry = disable();
    let mut peer = receive(&listener).await;
    peer.write_all(b"HTTP/1.1 204 No Content\r\n\r\n")
        .await
        .unwrap();
    assert_eq!(retry.await.unwrap().unwrap()["browserUse"], false);
}

#[tokio::test]
async fn unexpected_success_or_redirect_cannot_confirm_browser_cleanup() {
    let home = tempfile::tempdir().unwrap();
    let listener = UnixListener::bind(home.path().join("c.sock")).unwrap();
    let controls = Arc::new(PrivateControls::new(home.path(), None));
    let owner = Owner::new(home.path(), controls);

    for status in [
        "200 OK",
        "307 Temporary Redirect",
        "500 Internal Server Error",
    ] {
        let answer = async {
            let mut peer = receive(&listener).await;
            let response =
                format!("HTTP/1.1 {status}\r\nLocation: /cancel\r\nContent-Length: 0\r\n\r\n");
            peer.write_all(response.as_bytes()).await.unwrap();
        };

        let (result, ()) = tokio::join!(owner.update(json!({"browserUse":false})), answer);
        assert!(matches!(
            result,
            Err(SettingsError::CancellationUnconfirmed)
        ));
    }
}
