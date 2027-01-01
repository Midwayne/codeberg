use axum::body::{Body, Bytes};
use axum::extract::Request;
use axum::http::{HeaderMap, Version};
use axum::response::Response;
use hyper::body::{Body as HttpBody, Frame, Incoming, SizeHint};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::net::UnixStream;
use tokio::task::JoinHandle;

pub async fn send(socket: &Path, mut request: Request) -> Result<Response, ()> {
    let stream = UnixStream::connect(socket).await.map_err(|_| ())?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|_| ())?;

    let driver = Driver(tokio::spawn(async move {
        let _ = connection.await;
    }));

    *request.version_mut() = Version::HTTP_11;
    strip_transport(request.headers_mut());

    let response = sender.send_request(request).await.map_err(|_| ())?;
    let (mut parts, incoming) = response.into_parts();
    strip_transport(&mut parts.headers);

    let body = Body::new(Forwarded {
        incoming,
        _driver: driver,
    });
    Ok(Response::from_parts(parts, body))
}

fn strip_transport(headers: &mut HeaderMap) {
    for name in [
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "proxy-connection",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
    ] {
        headers.remove(name);
    }
}

// Own the connection while awaiting headers and throughout the response.
// A disconnected browser must close even an idle event stream immediately.
struct Driver(JoinHandle<()>);

impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Forwarded {
    incoming: Incoming,
    _driver: Driver,
}

impl HttpBody for Forwarded {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        Pin::new(&mut self.incoming).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.incoming.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.incoming.size_hint()
    }
}
