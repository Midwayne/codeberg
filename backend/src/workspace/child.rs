//! Run a child process to completion or kill it at a deadline.

use std::io::Read;
use std::process::{Child, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

/// Wait for exit, killing the child at the deadline. `None` means it timed out.
pub(super) fn wait(child: &mut Child, deadline: Instant) -> Option<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Collect stdout and stderr concurrently so neither pipe can fill and stall.
pub(super) fn output(
    mut child: Child,
    deadline: Instant,
) -> Option<(ExitStatus, Vec<u8>, Vec<u8>)> {
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    thread::scope(|scope| {
        let out = scope.spawn(move || drain(stdout));
        let err = scope.spawn(move || drain(stderr));
        let status = wait(&mut child, deadline);

        let out = out.join().unwrap_or_default();
        let err = err.join().unwrap_or_default();

        status.map(|status| (status, out, err))
    })
}

fn drain(stream: Option<impl Read>) -> Vec<u8> {
    let mut bytes = Vec::new();

    if let Some(mut stream) = stream {
        let _ = stream.read_to_end(&mut bytes);
    }

    bytes
}
