use super::MAX;
use crate::api::{Error, Result, INVALID};
use std::path::Path;
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

// All operands have been separated from flags. Only rg and grep may walk
// directories. Filters receive bytes on stdin, never a caller-supplied filename.
pub(super) fn execute(
    cmd: &str,
    args: &[String],
    root: &Path,
    input: Vec<u8>,
    first: bool,
    deadline: Instant,
) -> Result<(Vec<u8>, i32)> {
    // Relative PATH entries could resolve to executables in an indexed repository.
    let path = std::env::var_os("PATH").unwrap_or_default();
    let absolute = std::env::split_paths(&path).filter(|p| p.is_absolute());

    let mut child = Command::new(cmd)
        .args(args)
        .current_dir(root)
        .env_clear()
        .env("PATH", std::env::join_paths(absolute).map_err(|_| INVALID)?)
        .env("LC_ALL", "C")
        .stdin(
            if matches!(cmd, "rg" | "grep") && input.is_empty() && first {
                Stdio::null()
            } else {
                Stdio::piped()
            },
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;

    let mut stdout = child.stdout.take().unwrap();
    let stdin = child.stdin.take();

    thread::scope(|scope| {
        scope.spawn(move || {
            if let Some(mut stream) = stdin {
                let _ = stream.write_all(&input);
            }
        });

        let reader = scope.spawn(move || {
            let mut bytes = Vec::new();
            stdout
                .by_ref()
                .take(MAX as u64 + 1)
                .read_to_end(&mut bytes)?;
            std::io::copy(&mut stdout, &mut std::io::sink())?;
            Ok::<_, std::io::Error>(bytes)
        });

        let code = wait_for_exit(&mut child, deadline)?;
        let bytes = reader.join().map_err(|_| INVALID)??;

        Ok((bytes, code))
    })
}

fn wait_for_exit(child: &mut Child, deadline: Instant) -> Result<i32> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code().unwrap_or(-1)),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error(504, "TIMEOUT"));
            }
        }
    }
}
