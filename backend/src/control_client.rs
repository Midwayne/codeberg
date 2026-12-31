//! A single read-only HTTP request, without redirects, proxy selection or retries.
use crate::control_input::Handoff;
use axum::body::{to_bytes, Body};
use hyper::client::conn::http1;
use hyper::header::{AUTHORIZATION, HOST};
use hyper::Request;
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;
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

    pub(crate) async fn status(&self) -> Option<Reply> {
        let request = get(self.endpoint(), &self.token);

        timeout(Duration::from_secs(5), request).await.ok()?.ok()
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
