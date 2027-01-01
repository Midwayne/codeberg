//! Run only with the matching demo bundle or a trusted local fault fixture.
mod frame;
mod handshake;
mod supervisor;
mod turns;
mod worker;

#[cfg(test)]
mod tests;

use std::{env, io};
use supervisor::Supervisor;

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (node, bundle, mode) = match args.as_slice() {
        [node, bundle] => (node, bundle, Mode::Startup),
        [node, bundle, flag] if flag == "--race" => (node, bundle, Mode::Race),
        [node, bundle, flag] if flag == "--turns" => (node, bundle, Mode::Turns),
        _ => {
            return Err(io::Error::other(
                "expected Node and demo bundle paths with optional --race or --turns",
            ))
        }
    };

    let home = tempfile::tempdir()?;
    let mut supervisor = Supervisor::new(node.as_ref(), bundle.as_ref(), home.path());

    match mode {
        Mode::Race => race_start(&mut supervisor).await?,
        Mode::Startup | Mode::Turns => {
            supervisor.start().await?;
        }
    }

    let mut worker = supervisor.into_worker().await?;
    let result = match mode {
        Mode::Turns => worker.replay().await,
        Mode::Startup | Mode::Race => Ok(()),
    };

    result.and(worker.close().await)
}

enum Mode {
    Startup,
    Race,
    Turns,
}

async fn race_start(supervisor: &mut Supervisor) -> io::Result<()> {
    loop {
        let (first, second) = tokio::join!(supervisor.start(), supervisor.start());
        match (first, second) {
            (Ok(a), Ok(b)) if a == b => return Ok(()),
            (Err(a), Err(b)) if a.kind() == b.kind() => {
                if !supervisor.retry_failed_start() {
                    return Err(a);
                }
            }
            _ => return Err(io::Error::other("inconsistent startup result")),
        }
    }
}
