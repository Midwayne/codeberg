//! Read only ordinary files below the configured UI directory. A missing
//! index delegates the embedded, model-titled fallback page to the agent.
use axum::body::Body;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use percent_encoding::percent_decode_str;
use rustix::fs::{openat, Mode, OFlags};
use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use tokio_util::io::ReaderStream;

const IMMUTABLE: &str = "public, max-age=31536000, immutable";
const CANVAS_POLICY: &str = concat!(
    "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; ",
    "img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; ",
    "worker-src 'self' blob:; frame-ancestors 'self'; object-src 'none'"
);

pub async fn serve(root: PathBuf, path: &str) -> Option<Response> {
    let Ok(decoded) = percent_decode_str(path).decode_utf8() else {
        return Some(missing());
    };

    if decoded.contains(['\0', '\\']) || decoded.split('/').any(|part| part == "..") {
        return Some(missing());
    }

    let relative = decoded.trim_start_matches('/').to_owned();
    let result = tokio::task::spawn_blocking(move || lookup(&root, &relative)).await;
    let mut response = match result {
        Ok(Ok(Some(asset))) => asset.response(),
        Ok(Ok(None)) => return None,
        Ok(Err(_)) | Err(_) => missing(),
    };

    if path == "/canvas" {
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CANVAS_POLICY),
        );
    }

    Some(response)
}

struct Asset {
    file: File,
    mime: &'static str,
    cache: &'static str,
}

impl Asset {
    fn response(self) -> Response {
        let stream = ReaderStream::new(tokio::fs::File::from_std(self.file));
        let headers = [
            (header::CONTENT_TYPE, self.mime),
            (header::CACHE_CONTROL, self.cache),
        ];

        (headers, Body::from_stream(stream)).into_response()
    }
}

fn missing() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(header::CACHE_CONTROL, "no-store")],
        "not found",
    )
        .into_response()
}

fn lookup(root: &Path, path: &str) -> io::Result<Option<Asset>> {
    let directory = match File::open(root) {
        Ok(directory) => directory,
        Err(error) if error.kind() == ErrorKind::NotFound && !path.starts_with("assets/") => {
            return Ok(None)
        }
        Err(error) => return Err(error),
    };

    if !path.is_empty() {
        if let Some(file) = open_file(&directory, path)? {
            return Ok(Some(Asset {
                file,
                mime: content_type(path),
                cache: IMMUTABLE,
            }));
        }

        if path.starts_with("assets/") {
            return Err(ErrorKind::NotFound.into());
        }
    }

    Ok(open_file(&directory, "index.html")?.map(|file| Asset {
        file,
        mime: content_type("index.html"),
        cache: "no-cache",
    }))
}

// Resolve each component relative to its open parent. NOFOLLOW protects
// intermediate directories as well as the final file during concurrent swaps.
fn open_file(directory: &File, path: &str) -> io::Result<Option<File>> {
    let mut current = directory.try_clone()?;
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;

    for component in Path::new(path).components() {
        current = match openat(&current, component.as_os_str(), flags, Mode::empty()) {
            Ok(fd) => File::from(fd),
            Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
    }

    Ok(current.metadata()?.is_file().then_some(current))
}

fn content_type(path: &str) -> &'static str {
    let extension = Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();

    match extension.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        _ => "application/octet-stream",
    }
}
