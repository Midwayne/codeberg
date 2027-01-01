//! Replay a settled journal on an isolated project copy.
#[cfg(unix)]
use codeberg_d::run_replay::settled_chunks;
#[cfg(unix)]
use std::{env, io, path::PathBuf};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("expected session directory")?);
    let mut field = || args.next().and_then(|arg| arg.into_string().ok());
    let chat = field().ok_or("expected chat id")?;
    let run = field().ok_or("expected run id")?;
    let after = field().ok_or("expected cursor")?.parse()?;
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    let chunks = settled_chunks(&root, &chat, &run, after)?;
    serde_json::to_writer(io::stdout().lock(), &chunks)?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This comparison requires Unix file identities.");
    std::process::exit(1);
}
