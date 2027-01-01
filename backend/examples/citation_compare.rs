//! Read a cited source from disposable keyed roots or a stopped fixture catalog.
use codeberg_d::{read_citation, startup_with_registry};
use std::{env, io, path::Path};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();

    let source = match args.as_slice() {
        [path, line] => read_citation(&env::var("CODEBERG_ROOTS")?, path, line.parse()?)?,
        [flag, home, project, path, line] if flag == "--project" => {
            let (_, registry) = startup_with_registry(Path::new(home), "", None)?;

            registry
                .citation(Some(project), path, line.parse()?)
                .await?
        }
        _ => return Err("expected [--project HOME ID] PATH LINE".into()),
    };

    serde_json::to_writer(io::stdout().lock(), &source)?;
    Ok(())
}
