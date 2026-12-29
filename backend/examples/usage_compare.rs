//! Report usage from an isolated, stopped ledger. Never serve a live request.
#[cfg(unix)]
use icu_collator::Collator;
#[cfg(unix)]
use icu_locale_core::Locale;
#[cfg(unix)]
use std::{env, io, path::Path};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [dir, start, end, kind, page, locale] = args.as_slice() else {
        return Err("expected USAGE_DIR START END KIND PAGE LOCALE".into());
    };

    let locale = locale.parse::<Locale>()?;
    let collator = Collator::try_new(locale.into(), Default::default())?;

    let report =
        codeberg_d::usage::report(Path::new(dir), start, end, kind, page.parse()?, |a, b| {
            collator.compare(a, b)
        })?;
    serde_json::to_writer(io::stdout().lock(), &report)?;
    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("The offline usage comparison requires Unix relative opens.");
    std::process::exit(1);
}
