use super::MAX;
use crate::api::{Error, Result, INVALID};
use crate::workspace::child;
use std::path::Path;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    thread,
    time::Instant,
};

const TIMED_OUT: Error = Error::new(504, "TIMEOUT", "pipe: timed out after 15s");

// All flags were validated and operands are repository files. Only the first
// stage reads files; later stages receive the previous stage's bytes on stdin.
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

    // ripgrep searches stdin instead of the tree whenever stdin is readable.
    let stdin = if matches!(cmd, "rg" | "grep") && first {
        Stdio::null()
    } else {
        Stdio::piped()
    };

    let mut process = Command::new(cmd)
        .args(args)
        .current_dir(root)
        .env_clear()
        .env("PATH", std::env::join_paths(absolute).map_err(|_| INVALID)?)
        .env("LC_ALL", "C")
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| Error::from(error).with(format!("pipe: {cmd}: could not start")))?;

    let mut stdout = process.stdout.take().unwrap();
    let stdin = process.stdin.take();

    thread::scope(|scope| {
        scope.spawn(move || {
            if let Some(mut stream) = stdin {
                let _ = stream.write_all(&input);
            }
        });

        // Keep the first MAX + 1 bytes and discard the rest so the child never blocks.
        let reader = scope.spawn(move || {
            let mut bytes = Vec::new();
            stdout
                .by_ref()
                .take(MAX as u64 + 1)
                .read_to_end(&mut bytes)?;
            std::io::copy(&mut stdout, &mut std::io::sink())?;
            Ok::<_, std::io::Error>(bytes)
        });

        let status = child::wait(&mut process, deadline).ok_or(TIMED_OUT)?;
        let bytes = reader.join().map_err(|_| INVALID)??;

        Ok((bytes, status.code().unwrap_or(-1)))
    })
}
