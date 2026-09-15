//! Biota: Living network ingress and safe fetch substrate.
//!
//! Provides SSRF-hardened media retrieval across HTTP, HTTPS, and local filesystem
//! (when permitted), ensuring that private subnets, cloud metadata endpoints,
//! and decompression bombs are blocked before bytes enter the media pipeline.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;
use url::Url;

use crate::apeiron::{ApeironBuffer, ApeironError};

#[derive(Debug, Error)]
pub enum BiotaError {
    #[error("Invalid source URL: {0}")]
    InvalidUrl(String),
    #[error("Unsupported URL scheme: {0}")]
    UnsupportedScheme(String),
    #[error("SSRF defense blocked target host/IP: {0}")]
    SsrfBlocked(String),
    #[error("Network fetch failed: {0}")]
    FetchFailed(String),
    #[error("HTTP response error: {status} {reason}")]
    HttpStatus { status: u16, reason: String },
    #[error("Source file exceeded limit ({0} bytes)")]
    ExceededSizeLimit(usize),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Apeiron buffer error: {0}")]
    Apeiron(#[from] ApeironError),
}

/// Configuration for the Biota ingress fetcher.
#[derive(Debug, Clone)]
pub struct BiotaConfig {
    /// Maximum permitted source file size in bytes (default: 32 MiB).
    pub max_source_size: usize,
    /// Request timeout (default: 15s).
    pub request_timeout: Duration,
    /// Allow local filesystem reads via `local:///path` (disabled by default in production).
    pub allow_local_fs: bool,
    /// Allowed local filesystem root if `allow_local_fs` is true.
    pub local_fs_root: Option<PathBuf>,
    /// Block private and cloud metadata addresses (default: true).
    pub block_private_networks: bool,
    /// User-Agent header string.
    pub user_agent: String,
}

impl Default for BiotaConfig {
    fn default() -> Self {
        Self {
            max_source_size: 32 * 1024 * 1024, // 32 MiB
            request_timeout: Duration::from_secs(15),
            allow_local_fs: false,
            local_fs_root: None,
            block_private_networks: true,
            user_agent: "TasmanianCloud-MediaProxy/1.0 (fold/biota)".to_string(),
        }
    }
}

/// The Biota Fetcher.
#[derive(Clone)]
pub struct BiotaFetcher {
    config: Arc<BiotaConfig>,
    client: reqwest::Client,
}

impl BiotaFetcher {
    pub fn new(config: BiotaConfig) -> Result<Self, BiotaError> {
        let client = reqwest::Client::builder()
            .timeout(config.request_timeout)
            .user_agent(&config.user_agent)
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| BiotaError::FetchFailed(e.to_string()))?;

        Ok(Self {
            config: Arc::new(config),
            client,
        })
    }

    /// Safely fetch media from a URL string and wrap it in an ApeironBuffer.
    pub async fn fetch(&self, raw_url: &str) -> Result<ApeironBuffer, BiotaError> {
        let parsed = Url::parse(raw_url).map_err(|e| BiotaError::InvalidUrl(e.to_string()))?;

        match parsed.scheme() {
            "http" | "https" => self.fetch_http(&parsed).await,
            "local" => self.fetch_local(&parsed).await,
            scheme => Err(BiotaError::UnsupportedScheme(scheme.to_string())),
        }
    }

    /// Safely fetch over HTTP/HTTPS with SSRF guards.
    async fn fetch_http(&self, url: &Url) -> Result<ApeironBuffer, BiotaError> {
        let host_str = url
            .host_str()
            .ok_or_else(|| BiotaError::InvalidUrl("Missing host in URL".to_string()))?;

        if self.config.block_private_networks {
            self.validate_host_safety(host_str).await?;
        }

        let resp = self
            .client
            .get(url.clone())
            .send()
            .await
            .map_err(|e| BiotaError::FetchFailed(e.to_string()))?;

        let status = resp.status();
        if !status.is_success() {
            return Err(BiotaError::HttpStatus {
                status: status.as_u16(),
                reason: status.canonical_reason().unwrap_or("Unknown").to_string(),
            });
        }

        // Check Content-Length header if present
        if let Some(content_length) = resp.content_length() {
            if content_length > self.config.max_source_size as u64 {
                return Err(BiotaError::ExceededSizeLimit(content_length as usize));
            }
        }

        // Stream body bytes with size limit guard
        let mut bytes = Vec::new();
        let mut stream = resp;
        while let Some(chunk) = stream
            .chunk()
            .await
            .map_err(|e| BiotaError::FetchFailed(e.to_string()))?
        {
            if bytes.len() + chunk.len() > self.config.max_source_size {
                return Err(BiotaError::ExceededSizeLimit(bytes.len() + chunk.len()));
            }
            bytes.extend_from_slice(&chunk);
        }

        let apeiron = ApeironBuffer::ingest(bytes, Some(self.config.max_source_size))?;
        Ok(apeiron)
    }

    /// Read from local filesystem if permitted.
    async fn fetch_local(&self, url: &Url) -> Result<ApeironBuffer, BiotaError> {
        if !self.config.allow_local_fs {
            return Err(BiotaError::UnsupportedScheme("local scheme disabled".to_string()));
        }

        let path_str = url.path();
        let path = PathBuf::from(path_str);

        if let Some(ref root) = self.config.local_fs_root {
            let canonical = path.canonicalize()?;
            let canonical_root = root.canonicalize()?;
            if !canonical.starts_with(canonical_root) {
                return Err(BiotaError::SsrfBlocked(format!(
                    "Path {:?} outside allowed root {:?}",
                    path, root
                )));
            }
        }

        let bytes = tokio::fs::read(&path).await?;
        let apeiron = ApeironBuffer::ingest(bytes, Some(self.config.max_source_size))?;
        Ok(apeiron)
    }

    /// SSRF validation: ensures target does not resolve to private, loopback, or metadata addresses.
    async fn validate_host_safety(&self, host_str: &str) -> Result<(), BiotaError> {
        if host_str.eq_ignore_ascii_case("localhost") {
            return Err(BiotaError::SsrfBlocked("localhost is blocked".to_string()));
        }

        // Direct IP check
        if let Ok(ip) = host_str.parse::<IpAddr>() {
            if is_restricted_ip(&ip) {
                return Err(BiotaError::SsrfBlocked(format!("Restricted IP: {}", ip)));
            }
            return Ok(());
        }

        // DNS resolution check
        let addrs = tokio::net::lookup_host(format!("{}:80", host_str))
            .await
            .map_err(|e| BiotaError::FetchFailed(format!("DNS lookup failed for {}: {}", host_str, e)))?;

        for socket_addr in addrs {
            let ip = socket_addr.ip();
            if is_restricted_ip(&ip) {
                return Err(BiotaError::SsrfBlocked(format!(
                    "Host {} resolves to restricted IP {}",
                    host_str, ip
                )));
            }
        }

        Ok(())
    }
}

/// Check if an IP address is in a private, loopback, link-local, or cloud metadata range.
pub fn is_restricted_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_restricted_ipv4(v4),
        IpAddr::V6(v6) => is_restricted_ipv6(v6),
    }
}

fn is_restricted_ipv4(ip: &Ipv4Addr) -> bool {
    let octets = ip.octets();
    // Loopback: 127.0.0.0/8
    if octets[0] == 127 {
        return true;
    }
    // 0.0.0.0/8
    if octets[0] == 0 {
        return true;
    }
    // RFC 1918 Private: 10.0.0.0/8
    if octets[0] == 10 {
        return true;
    }
    // RFC 1918 Private: 172.16.0.0/12
    if octets[0] == 172 && (16..=31).contains(&octets[1]) {
        return true;
    }
    // RFC 1918 Private: 192.168.0.0/16
    if octets[0] == 192 && octets[1] == 168 {
        return true;
    }
    // Carrier Grade NAT: 100.64.0.0/10
    if octets[0] == 100 && (64..=127).contains(&octets[1]) {
        return true;
    }
    // Link-local / AWS & Cloud Metadata: 169.254.0.0/16
    if octets[0] == 169 && octets[1] == 254 {
        return true;
    }
    // Broadcast: 255.255.255.255
    if *ip == Ipv4Addr::BROADCAST {
        return true;
    }
    false
}

fn is_restricted_ipv6(ip: &Ipv6Addr) -> bool {
    // Loopback ::1
    if ip.is_loopback() {
        return true;
    }
    // Unspecified ::
    if ip.is_unspecified() {
        return true;
    }
    // Unique local: fc00::/7
    let segs = ip.segments();
    if (segs[0] & 0xfe00) == 0xfc00 {
        return true;
    }
    // Link-local: fe80::/10
    if (segs[0] & 0xffc0) == 0xfe80 {
        return true;
    }
    // IPv4-mapped IPv6: ::ffff:0:0/96
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_restricted_ipv4(&v4);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ssrf_blocking_ips() {
        assert!(is_restricted_ip(&"127.0.0.1".parse().unwrap()));
        assert!(is_restricted_ip(&"127.1.2.3".parse().unwrap()));
        assert!(is_restricted_ip(&"10.0.0.1".parse().unwrap()));
        assert!(is_restricted_ip(&"10.254.254.254".parse().unwrap()));
        assert!(is_restricted_ip(&"172.16.0.1".parse().unwrap()));
        assert!(is_restricted_ip(&"172.31.255.255".parse().unwrap()));
        assert!(is_restricted_ip(&"192.168.1.1".parse().unwrap()));
        assert!(is_restricted_ip(&"169.254.169.254".parse().unwrap())); // AWS metadata
        assert!(is_restricted_ip(&"100.64.0.1".parse().unwrap()));
        assert!(is_restricted_ip(&"::1".parse().unwrap()));
        assert!(is_restricted_ip(&"fc00::1".parse().unwrap()));
        assert!(is_restricted_ip(&"fe80::1".parse().unwrap()));
        assert!(is_restricted_ip(&"::ffff:127.0.0.1".parse().unwrap()));

        // Public IPs allowed
        assert!(!is_restricted_ip(&"8.8.8.8".parse().unwrap()));
        assert!(!is_restricted_ip(&"1.1.1.1".parse().unwrap()));
        assert!(!is_restricted_ip(&"93.184.216.34".parse().unwrap()));
    }
}
