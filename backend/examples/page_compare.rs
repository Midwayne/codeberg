//! Compare stored pages in a disposable chat directory, without a listener.
#[cfg(unix)]
use codeberg_d::session_page::{json_page, sqlite_page};
#[cfg(unix)]
use std::{env, io, path::PathBuf};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let storage = args.next().ok_or("expected storage format")?;
    let dir = PathBuf::from(args.next().ok_or("expected chat directory")?);
    let mut field = || args.next().and_then(|arg| arg.into_string().ok());

    let id = field().ok_or("expected chat id")?;
    let offset = field().ok_or("expected offset")?.parse()?;
    let limit = field().ok_or("expected limit")?.parse()?;
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    let record = match storage.to_str() {
        Some("json") => json_page(&dir, &id, offset, limit)?,
        Some("sqlite") => sqlite_page(&dir, &id, offset, limit)?,
        _ => return Err("expected json or sqlite".into()),
    };

    serde_json::to_writer(io::stdout().lock(), &record)?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This comparison requires Unix file identities.");
    std::process::exit(1);
}
