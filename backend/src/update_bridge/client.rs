//! A single read-only HTTP request, without redirects, proxy selection or retries.
use super::{project, BrowserStatus, Reply, MAX_BODY};
use crate::control_input::Handoff;
use axum::body::{to_bytes, Body};
use hyper::client::conn::http1;
use hyper::header::{AUTHORIZATION, HOST};
use hyper::Request;
use hyper_util::rt::TokioIo;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;

pub(super) async fn status(bridge: &Handoff) -> BrowserStatus {
    let endpoint = SocketAddrV4::new(Ipv4Addr::LOCALHOST, bridge.port);
    let base = format!("http://{endpoint}");
    let request = get(endpoint, &bridge.token);

    match timeout(Duration::from_secs(5), request).await {
        Ok(Ok(reply)) => project(reply, &[&base, &bridge.token]),
        _ => super::unavailable(),
    }
}

async fn get(
    endpoint: SocketAddrV4,
    token: &str,
) -> Result<Reply, Box<dyn std::error::Error + Send + Sync>> {
    let socket = TcpStream::connect(endpoint).await?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(socket)).await?;

    let request = Request::get("/")
        .header(HOST, endpoint.to_string())
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())?;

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
