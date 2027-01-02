use crate::tools::web::{
    execute_web_search, fetch_url, fetch_url_with, search_provider_from_config, web_tool_specs,
    HostResolver, HttpTransport, RawBody, RawHttpResponse, SearxngProvider, WebConfig, WebError,
    WebSearchProvider, MAX_SEARCH_COUNT,
};
use async_trait::async_trait;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use url::Url;

struct StaticResolver(HashMap<String, Vec<SocketAddr>>);

#[async_trait]
impl HostResolver for StaticResolver {
    async fn resolve(&self, host: &str, _port: u16) -> Result<Vec<SocketAddr>, WebError> {
        Ok(self.0.get(host).cloned().unwrap_or_default())
    }
}

struct StubTransport {
    calls: Mutex<Vec<String>>,
    responses: Mutex<Vec<RawHttpResponse>>,
}

#[async_trait]
impl HttpTransport for StubTransport {
    async fn send(
        &self,
        url: &Url,
        _addrs: &[SocketAddr],
        _timeout: Duration,
        _cancel: &CancellationToken,
    ) -> Result<RawHttpResponse, WebError> {
        self.calls.lock().unwrap().push(url.to_string());
        Ok(self.responses.lock().unwrap().remove(0))
    }
}

async fn spawn_http_server(
    handler: impl Fn(String) -> (String, Option<Duration>) + Send + Sync + 'static,
) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };

            let hits = Arc::clone(&hits_clone);
            let handler = Arc::clone(&handler);

            tokio::spawn(async move {
                hits.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_owned();

                let (response, delay) = handler(path);

                if let Some(duration) = delay {
                    tokio::time::sleep(duration).await;
                }

                let _ = stream.write_all(response.as_bytes()).await;
            });
        }
    });

    (format!("http://{addr}"), hits)
}

#[tokio::test]
async fn blocks_redirect_to_loopback_before_requesting_target() {
    let mut dns = HashMap::new();
    dns.insert(
        "public.example".to_owned(),
        vec!["93.184.216.34:80".parse().unwrap()],
    );

    let resolver = StaticResolver(dns);
    let transport = StubTransport {
        calls: Mutex::new(Vec::new()),
        responses: Mutex::new(vec![
            RawHttpResponse {
                status: 302,
                reason: "Found".to_owned(),
                url: "http://public.example/start".to_owned(),
                content_type: String::new(),
                location: Some("http://127.0.0.1:9000/secret".to_owned()),
                body: RawBody::Bytes(Vec::new()),
            },
            RawHttpResponse {
                status: 200,
                reason: "OK".to_owned(),
                url: "http://127.0.0.1:9000/secret".to_owned(),
                content_type: "text/plain".to_owned(),
                location: None,
                body: RawBody::Bytes(b"secret".to_vec()),
            },
        ]),
    };

    let cfg = WebConfig::default();
    let err = fetch_url_with(
        "http://public.example/start",
        &cfg,
        &resolver,
        &transport,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();

    assert_eq!(err.code(), "ssrf_blocked");
    assert_eq!(
        *transport.calls.lock().unwrap(),
        vec!["http://public.example/start"]
    );
}

#[tokio::test]
async fn fetch_url_handles_html_byte_cap_redirect_block_timeout_and_cancel() {
    let (base, _hits) = spawn_http_server(|path| match path.as_str() {
        "/page" => {
            let body = "<html><head><title>Local</title></head><body><p>Hello world</p></body></html>";
            (
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ),
                None,
            )
        }
        "/big" => {
            let body = "a".repeat(500);
            (
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ),
                None,
            )
        }
        "/meta-redirect" => (
            "HTTP/1.1 302 Found\r\nLocation: http://metadata.google.internal/x\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            None,
        ),
        "/slow" => (
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_owned(),
            Some(Duration::from_millis(1_000)),
        ),
        _ => (
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            None,
        ),
    })
    .await;

    let cfg = WebConfig {
        allow_private: true,
        max_bytes: 100,
        timeout_ms: 2_000,
        ..WebConfig::default()
    };

    let page = fetch_url(&format!("{base}/page"), &cfg, &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(page.title, "Local");
    assert_eq!(page.text, "Hello world");
    assert!(!page.truncated);

    let big = fetch_url(&format!("{base}/big"), &cfg, &CancellationToken::new())
        .await
        .unwrap();
    assert!(big.truncated);
    assert_eq!(big.text.len(), 100);

    let meta_err = fetch_url(
        &format!("{base}/meta-redirect"),
        &cfg,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(meta_err.code(), "ssrf_blocked");

    let timeout_cfg = WebConfig {
        allow_private: true,
        timeout_ms: 250,
        ..WebConfig::default()
    };
    let timeout_err = fetch_url(
        &format!("{base}/slow"),
        &timeout_cfg,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(timeout_err.code(), "timeout");

    let cancel = CancellationToken::new();
    let cancel_trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        cancel_trigger.cancel();
    });

    let cancel_err = fetch_url(&format!("{base}/slow"), &cfg, &cancel)
        .await
        .unwrap_err();
    assert_eq!(cancel_err.code(), "cancelled");
}

#[tokio::test]
async fn searxng_search_parses_results_caps_count_and_handles_errors() {
    let seen_paths = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = Arc::clone(&seen_paths);

    let (base, _) = spawn_http_server(move |path| {
        seen_clone.lock().unwrap().push(path.clone());

        if path.contains("q=forbidden") {
            return (
                "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
                None,
            );
        }

        if path.contains("q=slow") {
            return (
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 14\r\nConnection: close\r\n\r\n{\"results\":[]}".to_owned(),
                Some(Duration::from_millis(400)),
            );
        }

        let body = r#"{"results":[{"title":"A","url":"https://a.example","content":"snip"},{"url":"https://b.example"},{"title":"No URL","content":"drop"}]}"#;
        (
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
            None,
        )
    })
    .await;

    let cfg = WebConfig::from_lookup(|key| match key {
        "CODEBERG_WEB_USE" => Some("1".to_owned()),
        "CODEBERG_WEB_SEARCH_USE" => Some("1".to_owned()),
        "CODEBERG_SEARXNG_URL" => Some(format!("{base}/")),
        "CODEBERG_WEB_SEARCH_COUNT" => Some("2".to_owned()),
        "CODEBERG_WEB_TIMEOUT_MS" => Some("150".to_owned()),
        _ => None,
    });

    assert_eq!(web_tool_specs(&cfg).len(), 2);
    let provider = search_provider_from_config(&cfg).unwrap().unwrap();
    let json = execute_web_search(
        "rust async",
        Some(MAX_SEARCH_COUNT + 5),
        &cfg,
        provider.as_ref(),
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert_eq!(json["results"].as_array().unwrap().len(), 2);
    assert_eq!(json["results"][0]["title"], "A");
    assert_eq!(json["results"][0]["snippet"], "snip");
    assert_eq!(json["results"][1]["url"], "https://b.example");
    assert!(seen_paths.lock().unwrap()[0].contains("/search?q=rust+async&format=json"));

    let err = provider
        .search("forbidden", 5, &CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code(), "search_failed");

    let err = provider
        .search("slow", 5, &CancellationToken::new())
        .await
        .unwrap_err();
    assert_eq!(err.code(), "timeout");

    let cancel = CancellationToken::new();
    cancel.cancel();
    let direct = SearxngProvider::new(&base, 2_000).unwrap();
    let err = direct.search("rust", 2, &cancel).await.unwrap_err();
    assert_eq!(err.code(), "cancelled");

    let bad_scheme = SearxngProvider::new("file:///etc/passwd", 2_000).unwrap_err();
    assert_eq!(bad_scheme.code(), "unsupported_scheme");

    let ftp_scheme = SearxngProvider::new("ftp://search.example", 2_000).unwrap_err();
    assert_eq!(ftp_scheme.code(), "unsupported_scheme");
}

#[tokio::test]
async fn reqwest_transport_pins_trailing_dot_fqdn_without_fallback() {
    let (base, hits) = spawn_http_server(|_path| {
        let body = "<html><head><title>Pinned</title></head><body><p>ok</p></body></html>";
        (
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
            None,
        )
    })
    .await;

    let parsed = Url::parse(&base).unwrap();
    let port = parsed.port().unwrap();
    let pinned_addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();

    let mut dns = HashMap::new();
    dns.insert("pinned.invalid".to_owned(), vec![pinned_addr]);
    let resolver = StaticResolver(dns);

    let cfg = WebConfig {
        allow_private: true,
        timeout_ms: 2_000,
        ..WebConfig::default()
    };

    let page = fetch_url_with(
        &format!("http://pinned.invalid.:{port}/page"),
        &cfg,
        &resolver,
        &crate::tools::web::ReqwestTransport,
        &CancellationToken::new(),
    )
    .await
    .unwrap();

    assert_eq!(page.title, "Pinned");
    assert_eq!(page.text, "ok");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn blocks_https_to_http_downgrade_redirect_and_skips_binary_body_read() {
    let mut dns = HashMap::new();
    dns.insert(
        "secure.example".to_owned(),
        vec!["93.184.216.34:443".parse().unwrap()],
    );
    let resolver = StaticResolver(dns);

    let downgrade_transport = StubTransport {
        calls: Mutex::new(Vec::new()),
        responses: Mutex::new(vec![RawHttpResponse {
            status: 301,
            reason: "Moved Permanently".to_owned(),
            url: "https://secure.example/start".to_owned(),
            content_type: String::new(),
            location: Some("http://secure.example/insecure".to_owned()),
            body: RawBody::Bytes(Vec::new()),
        }]),
    };

    let cfg = WebConfig::default();
    let err = fetch_url_with(
        "https://secure.example/start",
        &cfg,
        &resolver,
        &downgrade_transport,
        &CancellationToken::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code(), "invalid_redirect");
    assert_eq!(downgrade_transport.calls.lock().unwrap().len(), 1);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = stream.read(&mut buf).await;
            let headers =
                "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Length: 999999\r\n\r\n";
            let _ = stream.write_all(headers.as_bytes()).await;
            tokio::time::sleep(Duration::from_secs(10)).await;
        }
    });

    let bin_cfg = WebConfig {
        allow_private: true,
        timeout_ms: 400,
        ..WebConfig::default()
    };

    let page = fetch_url(
        &format!("http://{addr}/file.pdf"),
        &bin_cfg,
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(page.text, "[unsupported content-type: application/pdf]");
    assert!(!page.truncated);
}
