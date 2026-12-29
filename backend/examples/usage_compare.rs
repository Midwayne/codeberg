//! Report usage from an isolated, stopped ledger. Never serve a live request.
#[cfg(unix)]
use std::{env, io, path::Path};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [dir, start, end, kind, page] = args.as_slice() else {
        return Err("expected USAGE_DIR START END KIND PAGE".into());
    };

    let report = codeberg_d::usage::report(Path::new(dir), start, end, kind, page.parse()?)?;
    serde_json::to_writer(io::stdout().lock(), &report)?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("The offline usage comparison requires Unix relative opens.");
    std::process::exit(1);
}
