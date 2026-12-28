//! List journal checks needed on an isolated project copy.
#[cfg(unix)]
use codeberg_d::sidebar::json_recovery;
#[cfg(unix)]
use std::{env, io, path::PathBuf};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("expected session directory")?);
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    serde_json::to_writer(io::stdout().lock(), &json_recovery(&root)?)?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This comparison requires Unix file identities.");
    std::process::exit(1);
}
