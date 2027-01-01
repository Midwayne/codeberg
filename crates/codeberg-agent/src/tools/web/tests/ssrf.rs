use crate::tools::web::{
    is_private_host, validate_and_resolve, validate_url, HostResolver, WebError,
};
use async_trait::async_trait;
use std::collections::HashMap;
use std::net::SocketAddr;

struct MapResolver(HashMap<String, Vec<SocketAddr>>);

#[async_trait]
impl HostResolver for MapResolver {
    async fn resolve(&self, host: &str, _port: u16) -> Result<Vec<SocketAddr>, WebError> {
        Ok(self.0.get(host).cloned().unwrap_or_default())
    }
}

#[test]
fn flags_private_loopback_ula_link_local_metadata_and_mapped_hosts() {
    let blocked = [
        "localhost",
        "app.localhost",
        "localhost.",
        "printer.local",
        "127.0.0.1",
        "127.255.255.1",
        "10.0.0.1",
        "10.255.255.255",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "169.254.169.254",
        "0.0.0.0",
        "224.0.0.1",
        "::1",
        "[::1]",
        "::",
        "fe80::1",
        "febf::1234",
        "fc00::1",
        "fd12:3456::1",
        "ff02::1",
        "::ffff:127.0.0.1",
        "::ffff:169.254.169.254",
        "::ffff:10.0.0.5",
        "::ffff:192.168.1.2",
        "::127.0.0.1",
        "100.64.0.1",
        "100.127.255.254",
        "198.18.0.1",
        "198.19.255.254",
        "192.0.0.1",
        "192.0.2.1",
        "198.51.100.1",
        "203.0.113.1",
        "64:ff9b::127.0.0.1",
        "64:ff9b:1::1",
        "2002:7f00:0001::1",
        "2001:0::1",
        "::ffff:0:127.0.0.1",
        "100::1",
    ];

    for host in blocked {
        assert!(is_private_host(host), "expected {host} to be blocked");
    }
}

#[test]
fn allows_public_hosts_and_addresses() {
    let allowed = [
        "example.com",
        "docs.rs",
        "8.8.8.8",
        "1.1.1.1",
        "100.63.255.255",
        "100.128.0.1",
        "172.15.255.255",
        "172.32.0.1",
        "198.17.255.255",
        "198.20.0.1",
        "2001:4860:4860::8888",
        "::ffff:8.8.8.8",
    ];

    for host in allowed {
        assert!(!is_private_host(host), "expected {host} to be allowed");
    }
}

#[test]
fn validate_url_enforces_scheme_metadata_and_allow_private_flag() {
    let err = validate_url("file:///etc/passwd", false).unwrap_err();
    assert_eq!(err.code(), "unsupported_scheme");

    let err = validate_url("ftp://example.com/a", false).unwrap_err();
    assert_eq!(err.code(), "unsupported_scheme");

    let err = validate_url("not a url", false).unwrap_err();
    assert_eq!(err.code(), "invalid_url");

    let err = validate_url("http://127.0.0.1:8080/health", false).unwrap_err();
    assert_eq!(err.code(), "ssrf_blocked");

    let err = validate_url("http://[::1]:8080/", false).unwrap_err();
    assert_eq!(err.code(), "ssrf_blocked");

    let err = validate_url("http://169.254.169.254/latest", false).unwrap_err();
    assert_eq!(err.code(), "ssrf_blocked");

    assert!(validate_url("http://127.0.0.1:8080/health", true).is_ok());

    // Cloud metadata hostnames stay blocked even when allow_private is enabled.
    let err =
        validate_url("http://metadata.google.internal./computeMetadata/v1/", true).unwrap_err();
    assert_eq!(err.code(), "ssrf_blocked");

    let err = validate_url("http://metadata.goog/x", true).unwrap_err();
    assert_eq!(err.code(), "ssrf_blocked");
}

#[tokio::test]
async fn validate_and_resolve_blocks_dns_names_resolving_to_private_ips() {
    let mut map = HashMap::new();
    map.insert(
        "rebind.example".to_owned(),
        vec![
            "93.184.216.34:443".parse().unwrap(),
            "127.0.0.1:443".parse().unwrap(),
        ],
    );
    map.insert(
        "ula.example".to_owned(),
        vec!["[fd00::1]:80".parse().unwrap()],
    );
    map.insert(
        "pub.example".to_owned(),
        vec!["93.184.216.34:443".parse().unwrap()],
    );

    let resolver = MapResolver(map);

    let err = validate_and_resolve("https://rebind.example/", false, &resolver)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "ssrf_blocked");

    let err = validate_and_resolve("http://ula.example/", false, &resolver)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "ssrf_blocked");

    let (_, addrs) = validate_and_resolve("https://rebind.example/", true, &resolver)
        .await
        .unwrap();
    assert_eq!(addrs.len(), 2);

    let (_, pub_addrs) = validate_and_resolve("https://pub.example/", false, &resolver)
        .await
        .unwrap();
    assert_eq!(pub_addrs, vec!["93.184.216.34:443".parse().unwrap()]);
}
