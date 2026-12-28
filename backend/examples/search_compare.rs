//! Replay a query against synthetic messages on stdin or a disposable store.
use codeberg_d::session_search::Query;
use serde_json::Value;
use std::{env, io};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let raw = args.next().ok_or("expected query")?;

    if let Some(storage) = args.next() {
        let dir = args.next().ok_or("expected store")?;
        #[cfg(unix)]
        if storage == "json" {
            let hits = codeberg_d::session_search::json_search(dir.as_ref(), &raw)?;
            serde_json::to_writer(io::stdout().lock(), &hits)?;
            return Ok(());
        }
        return Err(format!("unsupported {storage} store {dir}").into());
    }

    let messages: Vec<Value> = serde_json::from_reader(io::stdin().lock())?;
    let mut hits = Vec::new();

    if let Some(query) = Query::new(&raw) {
        for (index, message) in messages.iter().enumerate() {
            if let Some(hit) = query.message(message, index)? {
                hits.push(hit);
            }
        }
    }

    serde_json::to_writer(io::stdout().lock(), &hits)?;
    Ok(())
}
