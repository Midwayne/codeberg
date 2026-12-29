//! Run only with the matching demo bundle or a trusted local fault fixture.
mod handshake;
mod supervisor;
mod worker;

#[cfg(test)]
mod tests;

use std::{env, io};
use supervisor::Supervisor;

#[tokio::main(flavor = "current_thread")]
async fn main() -> io::Result<()> {
    let mut args: Vec<_> = env::args_os().skip(1).collect();
    let race = args.last().is_some_and(|arg| arg == "--race");
    if race {
        args.pop();
    }

    let [node, bundle] = args.as_slice() else {
        return Err(io::Error::other(
            "expected paths to Node and the demo bundle",
        ));
    };

    let home = tempfile::tempdir()?;
    let mut supervisor = Supervisor::new(node.as_ref(), bundle.as_ref(), home.path());

    if race {
        race_start(&mut supervisor).await?;
    } else {
        supervisor.start().await?;
    }

    supervisor.close().await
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
