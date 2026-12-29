//! Inspect a disposable catalog without opening jobs or starting any timers.
#[cfg(unix)]
use std::{env, io, path::PathBuf};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let home = PathBuf::from(args.next().ok_or("expected synthetic home")?);
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    let discovery = codeberg_d::discover_queues(&home)?;
    serde_json::to_writer(io::stdout().lock(), &discovery)?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("Queue comparison requires Unix relative opens.");
    std::process::exit(1);
}
