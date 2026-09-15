//! Server binary entrypoint for tas-media-proxy.
//!
//! Exposes the sovereign ImgProxy-compatible media processing surface over HTTP.

use bytes::Bytes;
use http::Request;
use std::env;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tracing::{error, info, warn};

use tas_media_proxy::biota::BiotaConfig;
use tas_media_proxy::security::{KeySaltPair, SecurityConfig};
use tas_media_proxy::service::MediaProxyService;

const DEFAULT_BIND: &str = "0.0.0.0:8088";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    init_tracing();

    let bind_addr = env::var("BIND").unwrap_or_else(|_| DEFAULT_BIND.to_string());

    // Configure security keys & salts
    let mut security_config = SecurityConfig::new();

    let key_var = env::var("IMGPROXY_KEY").or_else(|_| env::var("TAS_MEDIA_PROXY_KEY"));
    let salt_var = env::var("IMGPROXY_SALT").or_else(|_| env::var("TAS_MEDIA_PROXY_SALT"));

    if let (Ok(key_str), Ok(salt_str)) = (key_var, salt_var) {
        let key = if let Ok(h) = hex::decode(key_str.trim()) {
            h
        } else {
            key_str.as_bytes().to_vec()
        };
        let salt = if let Ok(h) = hex::decode(salt_str.trim()) {
            h
        } else {
            salt_str.as_bytes().to_vec()
        };
        security_config.key_salts.push(KeySaltPair { key, salt });
        info!("Loaded HMAC signature key/salt pair");
    } else {
        warn!("No IMGPROXY_KEY/SALT provided; running in unsigned/development mode");
        security_config.allow_unsigned = true;
    }

    if let Ok(allow_unsigned) = env::var("ALLOW_UNSIGNED") {
        if allow_unsigned == "1" || allow_unsigned.eq_ignore_ascii_case("true") {
            security_config.allow_unsigned = true;
        }
    }

    if let Ok(sig_size_str) = env::var("SIGNATURE_SIZE") {
        if let Ok(size) = sig_size_str.parse::<usize>() {
            security_config.signature_size = size;
        }
    }

    // Optional Bearer secret token
    if let Ok(secret) = env::var("IMGPROXY_SECRET").or_else(|_| env::var("AUTH_TOKEN")) {
        if !secret.trim().is_empty() {
            info!("Loaded bearer authorization secret token");
            security_config.secret_token = Some(secret.trim().to_string());
        }
    }

    // Optional AES key for URL decryption
    if let Ok(aes_key_str) = env::var("IMGPROXY_AES_KEY").or_else(|_| env::var("TAS_MEDIA_PROXY_AES_KEY")) {
        let key_bytes = if let Ok(h) = hex::decode(aes_key_str.trim()) {
            h
        } else {
            aes_key_str.as_bytes().to_vec()
        };
        info!("Loaded AES key for URL decryption ({} bytes)", key_bytes.len());
        security_config.aes_key = Some(key_bytes);
    }

    // Configure Biota
    let mut biota_config = BiotaConfig::default();
    if let Ok(max_size_str) = env::var("MAX_SOURCE_SIZE") {
        if let Ok(size) = max_size_str.parse::<usize>() {
            biota_config.max_source_size = size;
        }
    }
    if let Ok(allow_local) = env::var("ALLOW_LOCAL_FS") {
        if allow_local == "1" || allow_local.eq_ignore_ascii_case("true") {
            biota_config.allow_local_fs = true;
        }
    }
    if let Ok(allow_priv) = env::var("ALLOW_PRIVATE_NETWORKS")
        .or_else(|_| env::var("IMGPROXY_ALLOW_LOOPBACK"))
        .or_else(|_| env::var("IMGPROXY_NETWORK_ALLOW_PRIVATE"))
    {
        if allow_priv == "1" || allow_priv.eq_ignore_ascii_case("true") {
            biota_config.block_private_networks = false;
        }
    }

    let service = Arc::new(MediaProxyService::new(security_config, biota_config)?);

    let listener = TcpListener::bind(&bind_addr).await?;
    info!("tas-media-proxy listening on http://{}", bind_addr);

    loop {
        let (mut socket, peer_addr) = match listener.accept().await {
            Ok(conn) => conn,
            Err(e) => {
                error!("TCP accept error: {}", e);
                continue;
            }
        };

        let svc = Arc::clone(&service);
        tokio::spawn(async move {
            if let Err(_e) = handle_connection(&mut socket, peer_addr, svc).await {
                // Connection closed or parsing error
            }
        });
    }
}

async fn handle_connection(
    socket: &mut tokio::net::TcpStream,
    _peer: SocketAddr,
    service: Arc<MediaProxyService>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let mut buf = vec![0u8; 8192];
    let n = socket.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }

    let request_str = String::from_utf8_lossy(&buf[..n]);
    let mut lines = request_str.lines();
    let request_line = match lines.next() {
        Some(l) => l,
        None => return Ok(()),
    };

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }

    let method_str = parts[0];
    let uri_str = parts[1];

    let mut req_builder = Request::builder()
        .method(method_str)
        .uri(uri_str);

    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            req_builder = req_builder.header(k.trim(), v.trim());
        }
    }

    let req = req_builder.body(Bytes::new()).unwrap_or_else(|_| {
        Request::builder()
            .uri("/")
            .body(Bytes::new())
            .unwrap()
    });

    let resp = service.handle_request(req).await;

    // Format HTTP/1.1 response
    let status = resp.status();
    let status_line = format!("HTTP/1.1 {} {}\r\n", status.as_u16(), status.canonical_reason().unwrap_or(""));
    let mut raw_response = Vec::new();
    raw_response.extend_from_slice(status_line.as_bytes());

    for (header_name, header_val) in resp.headers() {
        raw_response.extend_from_slice(header_name.as_str().as_bytes());
        raw_response.extend_from_slice(b": ");
        raw_response.extend_from_slice(header_val.as_bytes());
        raw_response.extend_from_slice(b"\r\n");
    }
    raw_response.extend_from_slice(b"\r\n");
    raw_response.extend_from_slice(resp.body());

    socket.write_all(&raw_response).await?;
    socket.flush().await?;
    Ok(())
}

fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
}
