//! HTTP service and request lifecycle handler.
//!
//! Handles cryptographic validation, Lorelake cache resolution, Biota safe
//! fetch, pipeline execution, ETag generation, and conditional 304 responses.

use bytes::Bytes;
use http::{header, Method, Request, Response, StatusCode};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tracing::error;

use crate::apeiron::ImageFormat;
use crate::biota::{BiotaConfig, BiotaFetcher};
use crate::cache::LorelakeMediaCache;
use crate::options::parse_path;
use crate::pipeline::process_media;
use crate::security::{SecurityChecker, SecurityConfig};

/// Operational metrics for the media proxy.
#[derive(Debug, Default)]
pub struct ProxyMetrics {
    pub requests_total: AtomicU64,
    pub cache_hits: AtomicU64,
    pub cache_misses: AtomicU64,
    pub errors_total: AtomicU64,
}

/// The Core Media Proxy Service.
#[derive(Clone)]
pub struct MediaProxyService {
    security: Arc<SecurityChecker>,
    biota: Arc<BiotaFetcher>,
    cache: Arc<LorelakeMediaCache>,
    metrics: Arc<ProxyMetrics>,
}

impl MediaProxyService {
    pub fn new(
        security_config: SecurityConfig,
        biota_config: BiotaConfig,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let security = Arc::new(SecurityChecker::new(security_config));
        let biota = Arc::new(BiotaFetcher::new(biota_config)?);
        let cache = Arc::new(LorelakeMediaCache::new());
        let metrics = Arc::new(ProxyMetrics::default());

        Ok(Self {
            security,
            biota,
            cache,
            metrics,
        })
    }

    /// Access metrics snapshot.
    pub fn metrics(&self) -> &ProxyMetrics {
        &self.metrics
    }

    /// Main HTTP request handler.
    pub async fn handle_request(&self, req: Request<Bytes>) -> Response<Bytes> {
        self.metrics.requests_total.fetch_add(1, Ordering::Relaxed);

        if req.method() != Method::GET && req.method() != Method::HEAD {
            return Response::builder()
                .status(StatusCode::METHOD_NOT_ALLOWED)
                .body(Bytes::from("Method not allowed"))
                .unwrap();
        }

        let uri_path = req.uri().path();

        // Check Bearer authorization token if configured
        let auth_hdr = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok());
        if let Err(e) = self.security.verify_auth_token(auth_hdr) {
            return Response::builder()
                .status(StatusCode::UNAUTHORIZED)
                .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                .body(Bytes::from(format!("{}", e)))
                .unwrap();
        }

        // 1. Health checks
        if uri_path == "/health" || uri_path == "/healthz" {
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Bytes::from(r#"{"status":"ok"}"#))
                .unwrap();
        }

        // 2. Metrics endpoint (supports both JSON and Prometheus exposition format)
        if uri_path == "/metrics" {
            let total = self.metrics.requests_total.load(Ordering::Relaxed);
            let hits = self.metrics.cache_hits.load(Ordering::Relaxed);
            let misses = self.metrics.cache_misses.load(Ordering::Relaxed);
            let errors = self.metrics.errors_total.load(Ordering::Relaxed);

            let accept_hdr = req
                .headers()
                .get(header::ACCEPT)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");

            if accept_hdr.contains("application/json") {
                let json = format!(
                    r#"{{"requests_total":{},"cache_hits":{},"cache_misses":{},"errors_total":{}}}"#,
                    total, hits, misses, errors
                );
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Bytes::from(json))
                    .unwrap();
            } else {
                let prom = format!(
                    "# HELP tas_media_proxy_requests_total Total number of HTTP requests processed\n\
                     # TYPE tas_media_proxy_requests_total counter\n\
                     tas_media_proxy_requests_total {}\n\
                     # HELP tas_media_proxy_cache_hits Total number of Lorelake cache hits\n\
                     # TYPE tas_media_proxy_cache_hits counter\n\
                     tas_media_proxy_cache_hits {}\n\
                     # HELP tas_media_proxy_cache_misses Total number of Lorelake cache misses\n\
                     # TYPE tas_media_proxy_cache_misses counter\n\
                     tas_media_proxy_cache_misses {}\n\
                     # HELP tas_media_proxy_errors_total Total number of failed requests\n\
                     # TYPE tas_media_proxy_errors_total counter\n\
                     tas_media_proxy_errors_total {}\n",
                    total, hits, misses, errors
                );
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8")
                    .body(Bytes::from(prom))
                    .unwrap();
            }
        }

        if uri_path == "/favicon.ico" {
            return Response::builder()
                .status(StatusCode::NO_CONTENT)
                .body(Bytes::new())
                .unwrap();
        }

        // 3. Process media transformation
        match self.process_media_request(&req, uri_path).await {
            Ok(resp) => resp,
            Err((status, msg)) => {
                self.metrics.errors_total.fetch_add(1, Ordering::Relaxed);
                error!("Request error ({}): {}", status, msg);
                Response::builder()
                    .status(status)
                    .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                    .body(Bytes::from(msg))
                    .unwrap_or_else(|_| Response::new(Bytes::from("Internal Server Error")))
            }
        }
    }

    async fn process_media_request(
        &self,
        req: &Request<Bytes>,
        uri_path: &str,
    ) -> Result<Response<Bytes>, (StatusCode, String)> {
        // Parse request URL and options
        let parsed = parse_path(uri_path)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("Invalid path: {}", e)))?;

        // Verify cryptographic signature
        self.security
            .verify_signature(&parsed.signature, &parsed.path_to_verify)
            .map_err(|e| (StatusCode::FORBIDDEN, format!("Signature error: {}", e)))?;

        // Verify expiration
        self.security
            .verify_expiration(parsed.options.expires)
            .map_err(|e| (StatusCode::GONE, format!("Expired: {}", e)))?;

        // Decrypt source URL if encrypted
        let source_url = if parsed.is_encrypted {
            self.security
                .decrypt_url(&parsed.source_url)
                .map_err(|e| (StatusCode::FORBIDDEN, format!("Decryption error: {}", e)))?
        } else {
            parsed.source_url.clone()
        };

        // Ingest source media via Biota (safe fetch with SSRF guards)
        let apeiron = match self.biota.fetch(&source_url).await {
            Ok(buf) => buf,
            Err(e) => {
                if let Some(ref fallback_url) = parsed.options.fallback_image_url {
                    self.biota
                        .fetch(fallback_url)
                        .await
                        .map_err(|fe| (StatusCode::BAD_GATEWAY, format!("Failed to fetch source ({}) and fallback ({})", e, fe)))?
                } else {
                    return Err((StatusCode::BAD_GATEWAY, format!("Failed to fetch source: {}", e)));
                }
            }
        };

        // Ingest remote watermark media if watermark_url is specified
        let watermark_apeiron = if let Some(ref wm_url) = parsed.options.watermark_url {
            self.biota.fetch(wm_url).await.ok()
        } else {
            None
        };

        // Determine target format
        let target_format = parsed.options.target_format.unwrap_or_else(|| {
            match apeiron.format() {
                ImageFormat::Png => ImageFormat::Png,
                ImageFormat::WebP => ImageFormat::WebP,
                _ => ImageFormat::Jpeg,
            }
        });

        // Compute Lorelake cache key
        let canonical_dsl = parsed.options.canonical_dsl();
        let cache_key = LorelakeMediaCache::compute_key(apeiron.id(), &canonical_dsl, target_format);

        // Check conditional ETag header from client
        let if_none_match = req
            .headers()
            .get(header::IF_NONE_MATCH)
            .and_then(|v| v.to_str().ok());

        // Query Lorelake cache
        if let Some((cached_bytes, version_hash)) = self.cache.get(&cache_key).await {
            self.metrics.cache_hits.fetch_add(1, Ordering::Relaxed);
            let etag_value = format!("W/\"{}\"", version_hash);

            // Conditional 304 check
            if let Some(inm) = if_none_match {
                if inm == etag_value || inm == version_hash || inm == "*" {
                    return Ok(Response::builder()
                        .status(StatusCode::NOT_MODIFIED)
                        .header(header::ETAG, etag_value)
                        .body(Bytes::new())
                        .unwrap());
                }
            }

            return self.build_media_response(
                cached_bytes,
                target_format,
                &etag_value,
                "HIT",
                parsed.options.filename.as_deref(),
            );
        }

        // Cache MISS: Execute transformation pipeline.
        //
        // `process_media` is synchronous and CPU-bound (decode/resize/encode) — calling it
        // directly here would block whichever tokio async worker thread picks up this future
        // for the entire duration, starving every other request that worker thread would
        // otherwise service (I/O-bound work included), with no benefit from the runtime's
        // multi-core scheduling. `spawn_blocking` moves it onto tokio's dedicated blocking
        // thread pool (sized far larger than the async worker pool, default 512), so concurrent
        // requests actually run their CPU-bound work in parallel across cores instead of
        // serializing on however many async worker threads exist.
        self.metrics.cache_misses.fetch_add(1, Ordering::Relaxed);
        let options_for_blocking = parsed.options.clone();
        let (output_bytes, final_format) = tokio::task::spawn_blocking(move || {
            process_media(&apeiron, &options_for_blocking, watermark_apeiron.as_ref())
        })
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Processing task panicked: {}", e)))?
        .map_err(|e| (StatusCode::UNPROCESSABLE_ENTITY, format!("Processing failed: {}", e)))?;

        // Store into Lorelake chunk deduplicating cache
        let version_hash = self.cache.put(&cache_key, &output_bytes).await;
        let etag_value = format!("W/\"{}\"", version_hash);

        self.build_media_response(
            output_bytes,
            final_format,
            &etag_value,
            "MISS",
            parsed.options.filename.as_deref(),
        )
    }

    fn build_media_response(
        &self,
        bytes: Vec<u8>,
        format: ImageFormat,
        etag: &str,
        cache_status: &'static str,
        filename: Option<&str>,
    ) -> Result<Response<Bytes>, (StatusCode, String)> {
        let mut builder = Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, format.mime_type())
            .header(header::CONTENT_LENGTH, bytes.len().to_string())
            .header(header::ETAG, etag)
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
            .header("X-Cache", cache_status);

        if let Some(name) = filename {
            let disposition = format!("attachment; filename=\"{}\"", name);
            builder = builder.header(header::CONTENT_DISPOSITION, disposition);
        }

        builder
            .body(Bytes::from(bytes))
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_service_health_endpoint() {
        let sec = SecurityConfig {
            allow_unsigned: true,
            ..Default::default()
        };
        let biota = BiotaConfig::default();
        let service = MediaProxyService::new(sec, biota).unwrap();

        let req = Request::builder()
            .method(Method::GET)
            .uri("/health")
            .body(Bytes::new())
            .unwrap();

        let resp = service.handle_request(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers().get(header::CONTENT_TYPE).unwrap(), "application/json");
    }

    #[tokio::test]
    async fn test_service_metrics_endpoint() {
        let sec = SecurityConfig {
            allow_unsigned: true,
            ..Default::default()
        };
        let biota = BiotaConfig::default();
        let service = MediaProxyService::new(sec, biota).unwrap();

        let req = Request::builder()
            .method(Method::GET)
            .uri("/metrics")
            .body(Bytes::new())
            .unwrap();

        let resp = service.handle_request(req).await;
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
