//! One loopback control request, without redirects, proxy selection or retries.
use crate::control_input::{ControlPair, Handoff};
use axum::body::{to_bytes, Body};
use hyper::client::conn::http1;
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use hyper::Request;
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub(crate) const MAX_BODY: usize = 64 * 1024;

#[derive(Deserialize)]
pub struct Reply {
    pub(crate) code: u16,
    pub(crate) body: String,
}

impl Handoff {
    fn endpoint(&self) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port)
    }

    pub(crate) fn origin(&self) -> String {
        format!("http://{}", self.endpoint())
    }

    pub(crate) async fn check_update(&self) -> Option<Reply> {
        send(self, Request::post("/check").body(Body::empty()).ok()?).await
    }

    pub(crate) async fn restart_update(&self, version: Option<&str>) -> Option<Reply> {
        let body = match version.filter(|value| !value.is_empty()) {
            Some(value) => Body::from(serde_json::json!({"version": value}).to_string()),
            None => Body::empty(),
        };

        send(self, Request::post("/restart").body(body).ok()?).await
    }

    pub(crate) async fn status(&self) -> Option<Reply> {
        send(self, Request::get("/").body(Body::empty()).ok()?).await
    }
}

impl ControlPair {
    /// A reply from either service may mention the other service.
    pub(crate) fn with_private_values<T>(&self, project: impl FnOnce(&[&str]) -> T) -> T {
        project(&[
            &self.search.origin(),
            &self.update.origin(),
            &self.search.token,
            &self.update.token,
        ])
    }

    /// Only the search control accepts a configuration request.
    pub(crate) async fn configure_search(&self, enabled: bool) -> Option<Reply> {
        let body = serde_json::json!({"enabled": enabled}).to_string();
        let request = Request::put("/")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .ok()?;

        send(&self.search, request).await
    }
}

async fn send(bridge: &Handoff, request: Request<Body>) -> Option<Reply> {
    let exchange = exchange(bridge.endpoint(), &bridge.token, request);

    timeout(Duration::from_secs(5), exchange).await.ok()?.ok()
}

async fn exchange(
    endpoint: SocketAddrV4,
    token: &str,
    mut request: Request<Body>,
) -> Result<Reply, Box<dyn std::error::Error + Send + Sync>> {
    let headers = request.headers_mut();
    headers.insert(HOST, endpoint.to_string().parse()?);
    headers.insert(AUTHORIZATION, format!("Bearer {token}").parse()?);

    let socket = TcpStream::connect(endpoint).await?;
    request_once(socket, request).await
}

/// Drive one HTTP exchange inline so dropping the caller closes the socket.
pub(crate) async fn request_once(
    socket: impl AsyncRead + AsyncWrite + Unpin,
    request: Request<Body>,
) -> Result<Reply, Box<dyn std::error::Error + Send + Sync>> {
    let (mut sender, connection) = http1::handshake(TokioIo::new(socket)).await?;

    let read = async {
        let response = sender.send_request(request).await?;
        let code = response.status().as_u16();
        let bytes = to_bytes(Body::new(response.into_body()), MAX_BODY).await?;
        let body = String::from_utf8(bytes.to_vec())?;

        Ok(Reply { code, body })
    };

    tokio::pin!(read);
    tokio::select! {
        result = &mut read => result,
        _ = connection => read.await,
    }
}
