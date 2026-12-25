use super::Index;
use crate::workspace::Repo;
use serde_json::json;
use std::io::{self, Write};
use std::path::PathBuf;

/// Emit the same spans used by search without starting HTTP, a watcher or a model.
pub fn export_chunks(key: String, path: PathBuf) -> io::Result<()> {
    let repo = Repo {
        key,
        root: path.canonicalize()?,
    };

    if !repo.root.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }

    let index = Index::default().refresh(&[repo])?;
    let mut output = io::stdout().lock();

    for chunk in index.chunks() {
        let id = format!(
            "{}:{}:{}:{}",
            chunk.repo,
            chunk.path.display(),
            chunk.start_line,
            chunk.symbol
        );
        let row = json!({
            "id": id,
            "repo": chunk.repo,
            "path": chunk.path,
            "symbol": chunk.symbol,
            "kind": chunk.kind,
            "line": chunk.start_line,
            "end_line": chunk.end_line,
            "text": chunk.body(),
        });

        serde_json::to_writer(&mut output, &row)?;
        writeln!(output)?;
    }

    Ok(())
}
