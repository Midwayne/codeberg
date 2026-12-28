//! Local parity harness for an explicitly selected disposable chat directory.
#[cfg(unix)]
use codeberg_d::sidebar::{json_rows, sqlite_rows};
#[cfg(unix)]
use std::{env, io, path::PathBuf};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let storage = args.next().ok_or("expected json or sqlite")?;
    let dir = PathBuf::from(args.next().ok_or("expected a disposable chat directory")?);
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    let rows = match storage.to_str() {
        Some("json") => json_rows(&dir)?,
        Some("sqlite") => sqlite_rows(&dir)?,
        _ => return Err("expected json or sqlite".into()),
    };

    serde_json::to_writer(io::stdout().lock(), &rows)?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This comparison requires Unix file identities.");
    std::process::exit(1);
}
