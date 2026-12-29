//! Run only with the matching demo bundle or a trusted local fault fixture.
mod handshake;

#[cfg(test)]
mod tests;

use std::env;
use std::io;
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::time::{timeout, Duration};

const DEADLINE: Duration = Duration::from_secs(3);

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [node, bundle] = args.as_slice() else {
        return Err(io::Error::other(
            "expected paths to Node and the demo bundle",
        ));
    };

    let home = tempfile::tempdir()?;
    let mut child = spawn(node.as_ref(), bundle.as_ref(), home.path())?;
    let result = probe(&mut child).await;

    if result.is_err() {
        child.kill().await?;
    }

    result
}

fn spawn(node: &Path, bundle: &Path, home: &Path) -> io::Result<Child> {
    Command::new(node.canonicalize()?)
        .arg(bundle.canonicalize()?)
        .env_clear()
        .env("HOME", home)
        .env("CODEBERG_DEMO_AGENT", "1")
        .current_dir(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
}

async fn probe(child: &mut Child) -> io::Result<()> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("missing output pipe"))?;
    let mut output = BufReader::new(stdout);
    handshake::ready(&mut output, DEADLINE).await?;

    drop(child.stdin.take());

    timeout(DEADLINE, async {
        if output.read(&mut [0]).await? != 0 {
            return Err(io::Error::other("unexpected execution output"));
        }

        if !child.wait().await?.success() {
            return Err(io::Error::other("execution child failed"));
        }

        Ok(())
    })
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "execution shutdown timed out"))?
}
