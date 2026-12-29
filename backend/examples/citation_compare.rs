//! Read a cited source from explicit, disposable keyed roots.
use codeberg_d::read_citation;
use std::{env, io};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [path, line] = args.as_slice() else {
        return Err("expected PATH LINE and CODEBERG_ROOTS".into());
    };

    let source = read_citation(&env::var("CODEBERG_ROOTS")?, path, line.parse()?)?;
    serde_json::to_writer(io::stdout().lock(), &source)?;
    Ok(())
}
