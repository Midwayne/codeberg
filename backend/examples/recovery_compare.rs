//! List journal checks needed on an isolated project copy.
#[cfg(unix)]
use codeberg_d::sidebar::{json_recovery, sqlite_recovery};
#[cfg(unix)]
use std::{env, io, path::PathBuf};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("expected session directory")?);
    let storage = args.next().unwrap_or_else(|| "json".into());
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    let runs = match storage.to_str() {
        Some("json") => json_recovery(&root)?,
        Some("sqlite") => sqlite_recovery(&root)?,
        _ => return Err("expected json or sqlite".into()),
    };

    serde_json::to_writer(io::stdout().lock(), &runs)?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This comparison requires Unix file identities.");
    std::process::exit(1);
}
