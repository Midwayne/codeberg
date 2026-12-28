//! Replay a query against synthetic messages on stdin.
use codeberg_d::session_search::Query;
use serde_json::Value;
use std::{env, io};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raw = env::args().nth(1).ok_or("expected query")?;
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
