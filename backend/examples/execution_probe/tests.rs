use super::handshake::ready;
#[cfg(unix)]
use crate::supervisor::Supervisor;
use std::io::ErrorKind;
#[cfg(unix)]
use std::{fs, path::Path};
use tokio::io::{duplex, AsyncWriteExt, BufReader};
use tokio::time::Duration;
#[cfg(unix)]
use tokio::time::{sleep, timeout};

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

#[cfg(unix)]
#[tokio::test]
async fn dropping_the_first_waiter_does_not_replace_the_starting_child() {
    let home = tempfile::tempdir().unwrap();
    let script = home.path().join("fixture.sh");
    let log = home.path().join("starts");

    fs::write(
        &script,
        r#"echo $$ >> starts
while [ ! -f allow ]; do /bin/sleep 0.01; done
echo '{"version":1,"type":"ready"}'
read -r line || exit 0
"#,
    )
    .unwrap();

    let supervisor = Supervisor::new(Path::new("/bin/sh"), &script, home.path());

    tokio::select! {
        _ = supervisor.start() => panic!("startup should wait for permission"),
        observed = timeout(LIMIT, async {
            while !log.exists() {
                sleep(Duration::from_millis(5)).await;
            }
        }) => observed.unwrap(),
    }

    fs::write(home.path().join("allow"), "").unwrap();
    supervisor.start().await.unwrap();
    supervisor
        .into_worker()
        .await
        .unwrap()
        .close()
        .await
        .unwrap();

    assert_eq!(fs::read_to_string(log).unwrap().lines().count(), 1);
}
