//! Recover an interrupted run journal on an isolated project copy.
#[cfg(unix)]
use codeberg_d::run_replay::recover_run;
#[cfg(unix)]
use std::{env, io, path::PathBuf};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("expected session directory")?);
    let mut field = || args.next().and_then(|arg| arg.into_string().ok());
    let chat = field().ok_or("expected chat id")?;
    let run = field().ok_or("expected run id")?;
    let finished_at: i64 = field().ok_or("expected finishedAt timestamp")?.parse()?;

    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    let recovered = recover_run(&root, &chat, &run, finished_at)?;
    serde_json::to_writer(io::stdout().lock(), &recovered)?;

    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This comparison requires Unix file identities.");
    std::process::exit(1);
}
