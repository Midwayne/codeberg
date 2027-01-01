//! SSE UI Message Stream v1 framing and chat request validation helpers.
use axum::body::Body;
use axum::http::{header, HeaderName, HeaderValue};
use axum::response::{IntoResponse, Response};
use codeberg_d::run_manager::{RunHandle, RunStream};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(15);
static CHAT_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(crate) fn sse_response(run: &Arc<RunHandle>, mut stream: RunStream) -> Response {
    let (mut writer, reader) = tokio::io::duplex(64 * 1024);

    tokio::spawn(async move {
        loop {
            tokio::select! {
                next = stream.next() => match next {
                    Some(chunk) => {
                        let Ok(encoded) = serde_json::to_string(&chunk) else {
                            continue;
                        };
                        let frame = format!("data: {encoded}\n\n");
                        if writer.write_all(frame.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                    None => {
                        let _ = writer.write_all(b"data: [DONE]\n\n").await;
                        let _ = writer.shutdown().await;
                        break;
                    }
                },
                () = tokio::time::sleep(KEEPALIVE_INTERVAL) => {
                    if writer.write_all(b": keep-alive\n\n").await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut response = Body::from_stream(ReaderStream::new(reader)).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(
        HeaderName::from_static("x-vercel-ai-ui-message-stream"),
        HeaderValue::from_static("v1"),
    );
    headers.insert(
        HeaderName::from_static("x-accel-buffering"),
        HeaderValue::from_static("no"),
    );

    if let Ok(val) = HeaderValue::from_str(run.id()) {
        headers.insert(HeaderName::from_static("x-codeberg-run"), val);
    }
    headers.insert(
        HeaderName::from_static("x-codeberg-status"),
        HeaderValue::from_static(run.status().as_str()),
    );

    response
}

pub(crate) fn valid_ui_message(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };

    let valid_id = obj.get("id").and_then(Value::as_str).is_some();
    let valid_role = matches!(
        obj.get("role").and_then(Value::as_str),
        Some("user" | "assistant" | "system")
    );
    let valid_parts = obj.get("parts").is_some_and(Value::is_array);

    valid_id && valid_role && valid_parts
}

pub(crate) fn read_history(value: Option<&Value>) -> Result<Option<Vec<String>>, ()> {
    let Some(raw) = value else {
        return Ok(None);
    };

    let arr = raw.as_array().ok_or(())?;
    let mut ids = Vec::with_capacity(arr.len());
    for item in arr {
        ids.push(item.as_str().ok_or(())?.to_owned());
    }

    Ok(Some(ids))
}

pub(crate) fn generate_chat_id() -> String {
    let seq = CHAT_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u64(seq);
    let salt = hasher.finish();
    let digest = Sha256::digest(format!("{nanos}:{seq}:{salt}").as_bytes());

    format!("{digest:x}")[..32].to_owned()
}
