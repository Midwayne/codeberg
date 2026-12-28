//! Replay a query against synthetic messages on stdin or a disposable store.
use codeberg_d::session_search::Query;
#[cfg(unix)]
use codeberg_d::session_search::{json_search, sqlite_search, Scope};
use serde_json::Value;
use std::{env, io};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let raw = args.next().ok_or("expected query")?;

    if let Some(storage) = args.next() {
        let dir = args.next().ok_or("expected store")?;
        let scope = args.next().unwrap_or_else(|| "all".to_owned());
        if args.next().is_some() {
            return Err("unexpected argument".into());
        }
        return compare_store(&storage, &dir, &raw, &scope);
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

#[cfg(unix)]
fn compare_store(
    storage: &str,
    dir: &str,
    raw: &str,
    scope: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let scope = match scope {
        "all" => Scope::All,
        "pinned-chats" => Scope::PinnedChats,
        "pinned-messages" => Scope::PinnedMessages,
        _ => return Err("unknown search scope".into()),
    };

    let hits = match storage {
        "json" => json_search(dir.as_ref(), raw, scope)?,
        "sqlite" => sqlite_search(dir.as_ref(), raw, scope)?,
        _ => return Err("expected json or sqlite".into()),
    };

    serde_json::to_writer(io::stdout().lock(), &hits)?;
    Ok(())
}

#[cfg(not(unix))]
fn compare_store(_: &str, _: &str, _: &str, _: &str) -> Result<(), Box<dyn std::error::Error>> {
    Err("Store comparisons require Unix file identities".into())
}
