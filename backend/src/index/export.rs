use crate::index::Index;
use crate::workspace::Repo;
use serde_json::json;
use std::path::PathBuf;

/// Emit the same spans used by search without starting HTTP, a watcher or a model.
pub fn export_chunks(key: String, path: PathBuf) -> std::io::Result<()> {
    use std::io::Write;
    let repo = Repo {
        key,
        root: path.canonicalize()?,
    };
    if !repo.root.is_dir() {
        return Err(std::io::ErrorKind::NotADirectory.into());
    }
    let index = Index::default().refresh(&[repo])?;
    let mut output = std::io::stdout().lock();
    for file in index.files.values() {
        for c in &file.chunks {
            let row = json!({"id":format!("{}:{}:{}:{}",c.repo,c.path.display(),c.start_line,c.symbol),
                "repo":c.repo,"path":c.path,"symbol":c.symbol,"kind":c.kind,
                "line":c.start_line,"end_line":c.end_line,"text":c.body});
            serde_json::to_writer(&mut output, &row)?;
            writeln!(output)?;
        }
    }
    Ok(())
}
