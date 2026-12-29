use crate::handshake;
use std::io;
use std::path::Path;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, BufReader};
use tokio::process::{Child, ChildStdout, Command};
use tokio::time::{timeout, Duration};

const DEADLINE: Duration = Duration::from_secs(3);

pub struct Worker {
    child: Child,
    output: BufReader<ChildStdout>,
}

impl Worker {
    pub async fn start(node: &Path, bundle: &Path, home: &Path) -> io::Result<Self> {
        let mut child = Command::new(node.canonicalize()?)
            .arg(bundle.canonicalize()?)
            .env_clear()
            .env("HOME", home)
            .env("CODEBERG_DEMO_AGENT", "1")
            .current_dir(home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("missing output pipe"))?;
        let mut output = BufReader::new(stdout);

        if let Err(error) = handshake::ready(&mut output, DEADLINE).await {
            child.kill().await?;
            return Err(error);
        }

        Ok(Self { child, output })
    }

    pub fn pid(&self) -> io::Result<u32> {
        self.child
            .id()
            .ok_or_else(|| io::Error::other("missing child PID"))
    }

    pub async fn replay(&mut self) -> io::Result<()> {
        let stdin = self
            .child
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::other("missing input pipe"))?;
        crate::turns::replay(&mut self.output, stdin).await
    }

    pub async fn close(mut self) -> io::Result<()> {
        drop(self.child.stdin.take());

        let result = timeout(DEADLINE, self.wait()).await.unwrap_or_else(|_| {
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "execution shutdown timed out",
            ))
        });

        if result.is_err() {
            self.child.kill().await?;
        }

        result
    }

    async fn wait(&mut self) -> io::Result<()> {
        if self.output.read(&mut [0]).await? != 0 {
            return Err(io::Error::other("unexpected execution output"));
        }

        if !self.child.wait().await?.success() {
            return Err(io::Error::other("execution child failed"));
        }

        Ok(())
    }
}
