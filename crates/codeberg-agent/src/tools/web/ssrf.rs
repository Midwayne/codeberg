//! Async DNS resolution and IPv4/IPv6 SSRF guard for `fetch_url`.

use super::error::WebError;
use async_trait::async_trait;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use url::Url;

/// Cloud metadata hostnames blocked even when `allow_private` is enabled.
const BLOCKED_HOSTNAMES: [&str; 2] = ["metadata.google.internal", "metadata.goog"];

/// Abstraction over DNS resolution so tests can deterministically exercise DNS-to-private rejection.
#[async_trait]
pub trait HostResolver: Send + Sync {
    async fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, WebError>;
}

/// Default DNS resolver backed by `tokio::net::lookup_host`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemResolver;

#[async_trait]
impl HostResolver for SystemResolver {
    async fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, WebError> {
        let addrs = tokio::net::lookup_host((host, port))
            .await
            .map_err(|err| WebError::Network(format!("DNS lookup failed for {host}: {err}")))?;

        Ok(addrs.collect())
    }
}

/// Return true when an IPv4 address is loopback, unspecified, private, CGNAT, link-local,
/// documentation, benchmarking, or reserved.
pub fn is_private_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();

    a == 0
        || a == 10
        || (a == 100 && (64..=127).contains(&b))
        || a == 127
        || (a == 169 && b == 254)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 192 && b == 168)
        || (a == 198 && (18..=19).contains(&b))
        || (a == 198 && b == 51 && c == 100)
        || (a == 203 && b == 0 && c == 113)
        || a >= 224
}

/// Return true when an IPv6 address is loopback, unspecified, link-local, ULA, multicast,
/// translation/tunneling (NAT64, 6to4, Teredo, IPv4-translated), discard-only,
/// IPv4-mapped private, or IPv4-compatible private.
pub fn is_private_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return true;
    }

    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_ipv4(v4);
    }

    let segs = ip.segments();

    // Link-local fe80::/10 and unique-local fc00::/7.
    if (segs[0] & 0xffc0) == 0xfe80 || (segs[0] & 0xfe00) == 0xfc00 {
        return true;
    }

    // Discard-only 100::/64, NAT64 64:ff9b::/96 and 64:ff9b:1::/48,
    // 6to4 2002::/16, Teredo 2001::/32, and IPv4-translated ::ffff:0:0:0/96.
    if segs[..4] == [0x0100, 0, 0, 0]
        || segs[..6] == [0x0064, 0xff9b, 0, 0, 0, 0]
        || segs[..3] == [0x0064, 0xff9b, 0x0001]
        || segs[0] == 0x2002
        || (segs[0] == 0x2001 && segs[1] == 0x0000)
        || segs[..6] == [0, 0, 0, 0, 0xffff, 0]
    {
        return true;
    }

    // Deprecated IPv4-compatible IPv6 addresses (::a.b.c.d).
    if segs[..6] == [0; 6] {
        let octets = ip.octets();
        let v4 = Ipv4Addr::new(octets[12], octets[13], octets[14], octets[15]);
        return is_private_ipv4(v4);
    }

    false
}

/// Return true when an `IpAddr` must be blocked when `allow_private` is false.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_ipv4(v4),
        IpAddr::V6(v6) => is_private_ipv6(v6),
    }
}

/// Return true when a hostname or literal IP is loopback, mDNS, link-local, or private.
pub fn is_private_host(hostname: &str) -> bool {
    let host = normalize_host(hostname);

    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return true;
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_private_ip(ip);
    }

    false
}

/// Validate URL syntax, scheme, blocked metadata names, and literal private hosts.
pub fn validate_url(raw: &str, allow_private: bool) -> Result<Url, WebError> {
    let url = Url::parse(raw).map_err(|_| WebError::InvalidUrl {
        raw: raw.to_owned(),
    })?;

    if !matches!(url.scheme(), "http" | "https") {
        return Err(WebError::UnsupportedScheme {
            scheme: format!("{}:", url.scheme()),
        });
    }

    let Some(raw_host) = url.host_str() else {
        return Err(WebError::InvalidUrl {
            raw: raw.to_owned(),
        });
    };

    let host = normalize_host(raw_host);

    if BLOCKED_HOSTNAMES.contains(&host.as_str()) {
        return Err(WebError::SsrfBlocked {
            host: host.clone(),
            message: format!("refusing to fetch blocked host {host}"),
        });
    }

    if !allow_private && is_private_host(&host) {
        return Err(WebError::SsrfBlocked {
            host: host.clone(),
            message: format!(
                "refusing to fetch private/loopback host {host} (set CODEBERG_WEB_ALLOW_PRIVATE=1 to allow)"
            ),
        });
    }

    Ok(url)
}

/// Validate a URL and resolve its target addresses, rejecting private DNS resolutions
/// unless `allow_private` is enabled. Returns pinned addresses so callers avoid DNS rebinding.
pub async fn validate_and_resolve(
    raw: &str,
    allow_private: bool,
    resolver: &dyn HostResolver,
) -> Result<(Url, Vec<SocketAddr>), WebError> {
    let url = validate_url(raw, allow_private)?;
    let raw_host = url.host_str().unwrap_or_default();
    let host = normalize_host(raw_host);
    let port = url.port_or_known_default().unwrap_or(80);

    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok((url, vec![SocketAddr::new(ip, port)]));
    }

    let addrs = resolver.resolve(&host, port).await?;

    if addrs.is_empty() {
        return Err(WebError::Network(format!(
            "DNS lookup returned no addresses for {host}"
        )));
    }

    if !allow_private {
        for addr in &addrs {
            if is_private_ip(addr.ip()) {
                return Err(WebError::SsrfBlocked {
                    host: host.clone(),
                    message: format!(
                        "refusing to fetch {host}: resolved to private/loopback IP {} (set CODEBERG_WEB_ALLOW_PRIVATE=1 to allow)",
                        addr.ip()
                    ),
                });
            }
        }
    }

    Ok((url, addrs))
}

/// Normalize a host string by stripping IPv6 brackets, trailing FQDN dots, and lowercasing.
pub(crate) fn normalize_host(hostname: &str) -> String {
    hostname
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}
