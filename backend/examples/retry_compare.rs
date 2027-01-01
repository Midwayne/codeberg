//! Compare an agent-serialized request on an isolated, settled journal copy.
#[cfg(unix)]
use codeberg_d::run_replay::{compare_retry, retry_chunks, RetryIdentity};
#[cfg(unix)]
use std::{env, io, path::PathBuf};

#[cfg(unix)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(args.next().ok_or("expected session directory")?);
    let mut field = || args.next().and_then(|arg| arg.into_string().ok());
    let chat = field().ok_or("expected chat id")?;
    let request = field().ok_or("expected request id")?;
    let after = args
        .next()
        .map(|arg| {
            arg.into_string()
                .map_err(|_| "invalid cursor")?
                .parse::<usize>()
                .map_err(|_| "invalid cursor")
        })
        .transpose()?;

    if args.next().is_some() {
        return Err("unexpected argument".into());
    }

    let sent = io::read_to_string(io::stdin().lock())?;

    if let Some(cursor) = after {
        let chunks = retry_chunks(&root, &chat, &request, &sent, cursor)?;
        serde_json::to_writer(io::stdout().lock(), &chunks)?;
        return Ok(());
    }

    match compare_retry(&root, &chat, &request, &sent)? {
        RetryIdentity::Same => println!("same"),
        RetryIdentity::Conflict => println!("conflict"),
    }

    Ok(())
}

#[cfg(not(unix))]
fn main() {
    eprintln!("This comparison requires Unix file identities.");
    std::process::exit(1);
}
