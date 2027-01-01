use crate::frame;
use serde::Deserialize;
use serde_json::json;
use std::io;
use tokio::io::{AsyncBufRead, AsyncWrite};
use tokio::time::{timeout, Duration};

#[derive(Deserialize)]
struct Reply {
    version: u32,
    id: u64,
    #[serde(flatten)]
    body: Body,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Body {
    Event { data: Chunk },
    End { status: String },
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(rename = "type")]
    kind: String,
}

pub async fn replay(
    input: &mut (impl AsyncBufRead + Unpin),
    output: &mut (impl AsyncWrite + Unpin),
) -> io::Result<()> {
    for (id, prompt, cancel) in [(1, "think", true), (2, "plain", false)] {
        let turn = async {
            let start = json!({"version": 1, "op": "start", "id": id, "prompt": prompt});
            frame::send(output, start).await?;
            receive(input, output, id, cancel).await
        };

        let seconds = if cancel { 3 } else { 10 };
        timeout(Duration::from_secs(seconds), turn)
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "execution turn timed out"))??;
    }

    Ok(())
}

async fn receive(
    input: &mut (impl AsyncBufRead + Unpin),
    output: &mut (impl AsyncWrite + Unpin),
    id: u64,
    cancel: bool,
) -> io::Result<()> {
    let mut sent_cancel = false;
    let mut text = false;
    let mut finished = false;

    loop {
        let reply: Reply = frame::read(input).await?;
        if reply.version != 1 || reply.id != id {
            return Err(io::Error::other("unexpected execution reply"));
        }

        match reply.body {
            Body::Event { data } => {
                if finished || matches!(data.kind.as_str(), "error" | "abort") && !sent_cancel {
                    return Err(io::Error::other("invalid execution event"));
                }

                text |= data.kind == "text-delta";
                finished = data.kind == "finish";

                if cancel && !sent_cancel {
                    frame::send(output, json!({"version": 1, "op": "cancel", "id": id})).await?;
                    sent_cancel = true;
                }
            }
            Body::End { status } => {
                let valid = if cancel {
                    sent_cancel && status == "cancelled"
                } else {
                    text && finished && status == "completed"
                };

                return if valid {
                    Ok(())
                } else {
                    Err(io::Error::other("unexpected execution outcome"))
                };
            }
        }
    }
}
