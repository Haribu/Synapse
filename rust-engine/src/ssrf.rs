use reqwest::header::{HeaderMap, HeaderValue, LOCATION, USER_AGENT};
use reqwest::redirect::Policy;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use thiserror::Error;
use tokio::net::lookup_host;
use url::Url;

pub const MAX_RESPONSE_BYTES: usize = 10 * 1024 * 1024; // 10 MiB hard cap per fetch
pub const DNS_LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Error, PartialEq, Eq)]
pub enum SsrfError {
    #[error("Invalid URL format: {0}")]
    InvalidUrl(String),
    #[error("Invalid protocol '{0}'. Only HTTP and HTTPS are permitted.")]
    InvalidProtocol(String),
    #[error("Access to local, internal, or encoded hostname '{0}' is blocked for security.")]
    BlockedHostname(String),
    #[error("Access to private or reserved IP address '{0}' is blocked for security.")]
    BlockedIp(String),
    #[error("DNS resolution failed for '{0}': {1}")]
    DnsFailed(String, String),
    #[error("Too many redirects (>{0}) while fetching '{1}'")]
    TooManyRedirects(usize, String),
    #[error("Response exceeded {0} byte safety limit")]
    ResponseTooLarge(usize),
    #[error("HTTP transport error: {0}")]
    HttpError(String),
}

/// Checks whether an IPv4 address belongs to private, loopback, link-local,
/// CGNAT (100.64.0.0/10), cloud metadata (169.254.0.0/16), multicast, broadcast,
/// benchmarking, documentation, or reserved ranges.
pub fn is_private_or_reserved_ipv4(ipv4: Ipv4Addr) -> bool {
    let octets = ipv4.octets();
    if octets[0] == 0 {
        return true; // 0.0.0.0/8 unspecified ("this" network)
    }
    if ipv4.is_loopback()
        || ipv4.is_private()
        || ipv4.is_link_local()
        || ipv4.is_broadcast()
        || ipv4.is_multicast()
        || ipv4.is_documentation()
    {
        return true;
    }
    // Carrier-Grade NAT (RFC 6598): 100.64.0.0/10 (100.64.0.0 - 100.127.255.255)
    if octets[0] == 100 && (64..=127).contains(&octets[1]) {
        return true;
    }
    // IETF Protocol Assignments: 192.0.0.0/24
    if octets[0] == 192 && octets[1] == 0 && octets[2] == 0 {
        return true;
    }
    // Benchmarking (RFC 2544): 198.18.0.0/15
    if octets[0] == 198 && (octets[1] == 18 || octets[1] == 19) {
        return true;
    }
    // Reserved future use: 240.0.0.0/4
    if octets[0] >= 240 {
        return true;
    }
    false
}

/// Checks whether an IPv4 or IPv6 address (including IPv4-mapped IPv6 `::ffff:a.b.c.d`)
/// is private, loopback, link-local, unique-local, or otherwise non-public.
pub fn is_private_or_reserved_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_or_reserved_ipv4(v4),
        IpAddr::V6(v6) => {
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                return true;
            }
            if let Some(mapped_v4) = v6.to_ipv4_mapped() {
                return is_private_or_reserved_ipv4(mapped_v4);
            }
            let seg0 = v6.segments()[0];
            // Unique Local fc00::/7 (fc00..=fdff)
            if (seg0 & 0xfe00) == 0xfc00 {
                return true;
            }
            // Link-Local unicast fe80::/10 (fe80..=febf)
            if (seg0 & 0xffc0) == 0xfe80 {
                return true;
            }
            // Documentation 2001:db8::/32
            if seg0 == 0x2001 && v6.segments()[1] == 0x0db8 {
                return true;
            }
            false
        }
    }
}

fn is_encoded_numeric_or_octal_hostname(raw_host: &str) -> bool {
    if raw_host.is_empty() {
        return true;
    }
    // Pure integer IPv4 (e.g., 2130706433)
    if raw_host.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    // Hex IPv4 (e.g., 0x7f000001 or dotted hex 0x7f.0.0.1)
    let lower = raw_host.to_ascii_lowercase();
    lower.starts_with("0x")
        || lower.split('.').any(|part| {
            part.starts_with("0x")
                || (part.len() > 1
                    && part.starts_with('0')
                    && part.chars().all(|c| c.is_ascii_digit()))
        })
}

/// Synchronously validates URL scheme, hostname suffixes, encoded IPs, and literal IPs.
///Note: `url::Url::parse` automatically normalizes integer/hex IPs into dotted IPv4 in some cases,
///so we also inspect the raw authority host substring before normalization!
pub fn validate_safe_url(target_url: &str) -> Result<Url, SsrfError> {
    let trimmed = target_url.trim();
    if trimmed.is_empty() {
        return Err(SsrfError::InvalidUrl("Empty URL".to_string()));
    }

    // Inspect raw host token prior to Url::parse integer/hex normalization
    if let Some(after_scheme) = trimmed.split("://").nth(1) {
        let authority = after_scheme
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("");
        let host_port = authority.rsplit('@').next().unwrap_or(authority);
        let raw_host = if host_port.starts_with('[') {
            host_port
                .split(']')
                .next()
                .unwrap_or(host_port)
                .trim_start_matches('[')
        } else {
            host_port.split(':').next().unwrap_or(host_port)
        };
        if is_encoded_numeric_or_octal_hostname(raw_host) {
            return Err(SsrfError::BlockedHostname(raw_host.to_string()));
        }
    }

    let parsed = Url::parse(trimmed).map_err(|e| SsrfError::InvalidUrl(e.to_string()))?;

    match parsed.scheme() {
        "http" | "https" => {}
        other => return Err(SsrfError::InvalidProtocol(other.to_string())),
    }

    let host_str = parsed
        .host_str()
        .ok_or_else(|| SsrfError::InvalidUrl("Missing host".to_string()))?;
    let clean_host = host_str
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase();

    if clean_host == "localhost"
        || clean_host.ends_with(".localhost")
        || clean_host.ends_with(".local")
        || clean_host.ends_with(".internal")
        || clean_host == "metadata.google.internal"
    {
        return Err(SsrfError::BlockedHostname(clean_host));
    }

    if is_encoded_numeric_or_octal_hostname(&clean_host) {
        return Err(SsrfError::BlockedHostname(clean_host));
    }

    if let Ok(ip) = clean_host.parse::<IpAddr>() {
        if is_private_or_reserved_ip(ip) {
            return Err(SsrfError::BlockedIp(ip.to_string()));
        }
    }

    match parsed.host() {
        Some(url::Host::Ipv4(v4)) if is_private_or_reserved_ipv4(v4) => {
            return Err(SsrfError::BlockedIp(v4.to_string()));
        }
        Some(url::Host::Ipv6(v6)) if is_private_or_reserved_ip(IpAddr::V6(v6)) => {
            return Err(SsrfError::BlockedIp(v6.to_string()));
        }
        _ => {}
    }

    Ok(parsed)
}

/// Resolves a candidate URL (optionally relative to `base_url`) and verifies it passes `validate_safe_url`.
pub fn resolve_and_validate_url(candidate: &str, base_url: Option<&str>) -> Option<String> {
    let resolved = if candidate.starts_with("http://") || candidate.starts_with("https://") {
        candidate.trim().to_string()
    } else {
        let base = base_url?;
        let base_parsed = Url::parse(base).ok()?;
        base_parsed.join(candidate.trim()).ok()?.to_string()
    };

    validate_safe_url(&resolved).ok().map(|u| u.to_string())
}

/// Resolves DNS once via `tokio::net::lookup_host` and rejects if ANY returned IP is private/reserved.
pub async fn resolve_and_validate_dns(url: &Url) -> Result<Vec<SocketAddr>, SsrfError> {
    let port = url.port_or_known_default().unwrap_or(80);
    let host_raw = url
        .host_str()
        .ok_or_else(|| SsrfError::InvalidUrl("Missing host".to_string()))?;
    let clean_host = host_raw.trim_start_matches('[').trim_end_matches(']');

    if let Ok(ip) = clean_host.parse::<IpAddr>() {
        if is_private_or_reserved_ip(ip) {
            return Err(SsrfError::BlockedIp(ip.to_string()));
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }

    let addrs: Vec<SocketAddr> = tokio::time::timeout(
        DNS_LOOKUP_TIMEOUT,
        lookup_host((clean_host, port)),
    )
    .await
    .map_err(|_| {
        SsrfError::DnsFailed(
            clean_host.to_string(),
            format!("DNS lookup timed out after {}s", DNS_LOOKUP_TIMEOUT.as_secs()),
        )
    })?
    .map_err(|e| SsrfError::DnsFailed(clean_host.to_string(), e.to_string()))?
    .collect();

    if addrs.is_empty() {
        return Err(SsrfError::DnsFailed(
            clean_host.to_string(),
            "No A/AAAA records returned".to_string(),
        ));
    }

    for addr in &addrs {
        if is_private_or_reserved_ip(addr.ip()) {
            return Err(SsrfError::BlockedIp(addr.ip().to_string()));
        }
    }

    Ok(addrs)
}

#[derive(Debug, Clone)]
pub struct SafeFetchResponse {
    pub final_url: String,
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

/// SSRF-hardened, DNS-pinned HTTP GET fetcher.
/// Closes Node's DNS-rebinding TOCTOU window by resolving DNS once per hop, verifying all IPs,
/// and pinning `reqwest` socket connections directly via `.resolve_to_addrs(host, &validated_addrs)`.
pub async fn safe_fetch(
    target_url: &str,
    extra_headers: Option<HeaderMap>,
    max_redirects: usize,
    timeout: Duration,
) -> Result<SafeFetchResponse, SsrfError> {
    let mut current_url = target_url.to_string();

    for hop in 0..=max_redirects {
        let safe_url = validate_safe_url(&current_url)?;
        let validated_addrs = resolve_and_validate_dns(&safe_url).await?;

        let mut builder = reqwest::Client::builder()
            .redirect(Policy::none())
            .timeout(timeout);

        if let Some(url::Host::Domain(domain)) = safe_url.host() {
            builder = builder.resolve_to_addrs(domain, &validated_addrs);
        }

        let client = builder
            .build()
            .map_err(|e| SsrfError::HttpError(e.to_string()))?;

        let mut headers = extra_headers.clone().unwrap_or_default();
        if !headers.contains_key(USER_AGENT) {
            headers.insert(
                USER_AGENT,
                HeaderValue::from_static("Synapse-RS/0.1 (+https://github.com/Haribu/synapse)"),
            );
        }

        let resp = client
            .get(safe_url.as_str())
            .headers(headers)
            .send()
            .await
            .map_err(|e| SsrfError::HttpError(e.to_string()))?;

        let status = resp.status().as_u16();
        if (300..400).contains(&status) {
            if let Some(loc_val) = resp.headers().get(LOCATION) {
                let loc_str = loc_val
                    .to_str()
                    .map_err(|e| SsrfError::InvalidUrl(e.to_string()))?;
                if hop == max_redirects {
                    return Err(SsrfError::TooManyRedirects(
                        max_redirects,
                        target_url.to_string(),
                    ));
                }
                let next_url = safe_url
                    .join(loc_str)
                    .map_err(|e| SsrfError::InvalidUrl(e.to_string()))?;
                current_url = next_url.to_string();
                continue;
            }
        }

        let resp_headers = resp.headers().clone();
        if let Some(cl) = resp.content_length() {
            if cl as usize > MAX_RESPONSE_BYTES {
                return Err(SsrfError::ResponseTooLarge(MAX_RESPONSE_BYTES));
            }
        }
        let mut resp = resp;
        let mut body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| SsrfError::HttpError(e.to_string()))?
        {
            if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                return Err(SsrfError::ResponseTooLarge(MAX_RESPONSE_BYTES));
            }
            body.extend_from_slice(&chunk);
        }

        return Ok(SafeFetchResponse {
            final_url: safe_url.to_string(),
            status,
            headers: resp_headers,
            body,
        });
    }

    Err(SsrfError::TooManyRedirects(
        max_redirects,
        target_url.to_string(),
    ))
}

fn browser_profile_headers(chrome: bool, target_url: &str) -> HeaderMap {
    let mut h = HeaderMap::new();
    let origin = Url::parse(target_url)
        .ok()
        .map(|u| format!("{}://{}", u.scheme(), u.host_str().unwrap_or("")))
        .unwrap_or_else(|| "https://www.google.com".to_string());

    if chrome {
        h.insert(
            USER_AGENT,
            HeaderValue::from_static(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/134.0.0.0 Safari/537.36",
            ),
        );
        h.insert(
            reqwest::header::ACCEPT,
            HeaderValue::from_static(
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
            ),
        );
        h.insert(
            reqwest::header::ACCEPT_LANGUAGE,
            HeaderValue::from_static("en-US,en;q=0.9"),
        );
        h.insert(
            reqwest::header::REFERER,
            HeaderValue::from_static("https://www.google.com/"),
        );
        h.insert("sec-ch-ua", HeaderValue::from_static("\"Chromium\";v=\"134\", \"Not:A-Brand\";v=\"24\", \"Google Chrome\";v=\"134\""));
        h.insert("sec-ch-ua-mobile", HeaderValue::from_static("?0"));
        h.insert("sec-ch-ua-platform", HeaderValue::from_static("\"macOS\""));
        h.insert("sec-fetch-dest", HeaderValue::from_static("document"));
        h.insert("sec-fetch-mode", HeaderValue::from_static("navigate"));
        h.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        h.insert("upgrade-insecure-requests", HeaderValue::from_static("1"));
    } else {
        h.insert(
            USER_AGENT,
            HeaderValue::from_static(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:136.0) Gecko/20100101 Firefox/136.0",
            ),
        );
        h.insert(
            reqwest::header::ACCEPT,
            HeaderValue::from_static("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"),
        );
        h.insert(
            reqwest::header::ACCEPT_LANGUAGE,
            HeaderValue::from_static("en-US,en;q=0.5"),
        );
        if let Ok(hv) = HeaderValue::from_str(&format!("{origin}/")) {
            h.insert(reqwest::header::REFERER, hv);
        }
        h.insert("sec-fetch-dest", HeaderValue::from_static("document"));
        h.insert("sec-fetch-mode", HeaderValue::from_static("navigate"));
        h.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        h.insert("upgrade-insecure-requests", HeaderValue::from_static("1"));
    }
    h
}

/// Fetches a web article using realistic browser headers (Chrome macOS -> Firefox macOS fallback on 403/429/503),
/// while preserving full SSRF DNS-pinning and the 10 MiB response cap.
pub async fn safe_fetch_article(
    target_url: &str,
    max_redirects: usize,
    timeout: Duration,
) -> Result<SafeFetchResponse, SsrfError> {
    let chrome_headers = browser_profile_headers(true, target_url);
    let first = safe_fetch(target_url, Some(chrome_headers), max_redirects, timeout).await?;
    if matches!(first.status, 403 | 429 | 503) {
        let ff_headers = browser_profile_headers(false, target_url);
        if let Ok(second) = safe_fetch(target_url, Some(ff_headers), max_redirects, timeout).await {
            if (200..300).contains(&second.status) {
                return Ok(second);
            }
        }
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_rfc1918_loopback_cgnat_and_cloud_metadata_ipv4() {
        for blocked in [
            "http://127.0.0.1:3000/api/health",
            "http://0.0.0.0/",
            "http://10.0.0.5/internal",
            "http://172.16.0.1/admin",
            "http://172.31.255.254/admin",
            "http://192.168.1.254/router",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/tailscale",
            "http://100.127.255.1/cgnat",
        ] {
            assert!(
                validate_safe_url(blocked).is_err(),
                "Expected {blocked} to be blocked"
            );
        }
    }

    #[test]
    fn blocks_ipv6_loopback_unique_local_link_local_and_ipv4_mapped() {
        for blocked in [
            "http://[::1]:8080/",
            "http://[::]/",
            "http://[fe80::1]/",
            "http://[fc00::1]/",
            "http://[fd12:3456:789a::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:169.254.169.254]/",
        ] {
            assert!(
                validate_safe_url(blocked).is_err(),
                "Expected IPv6 {blocked} to be blocked"
            );
        }
    }

    #[test]
    fn blocks_internal_hostnames_numeric_hex_octal_and_bad_schemes() {
        for blocked in [
            "http://localhost/admin",
            "https://sub.localhost/test",
            "http://nas.local/feed.xml",
            "http://service.internal/rss",
            "http://metadata.google.internal/computeMetadata/v1/",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "file:///etc/passwd",
            "gopher://example.com:70/",
        ] {
            assert!(
                validate_safe_url(blocked).is_err(),
                "Expected {blocked} to be blocked"
            );
        }
    }

    #[test]
    fn allows_legitimate_public_http_and_https_urls() {
        assert!(validate_safe_url("https://krebsonsecurity.com/feed/").is_ok());
        assert!(validate_safe_url("http://172.32.0.1/public-outside-172-16-12").is_ok());
        assert!(validate_safe_url("https://100.128.0.1/public-outside-cgnat").is_ok());
        assert!(validate_safe_url("https://93.184.216.34/rss.xml").is_ok());
    }
}
