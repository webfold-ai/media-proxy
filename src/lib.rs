//! tas-media-proxy: Sovereign Media Proxy for Tasmanian Cloud.
//!
//! Subsumes the imgproxy feature set natively in pure Rust:
//! - Apeiron: Content-addressed primordial unformed media buffers (BLAKE3).
//! - Biota: Safe network ingress and SSRF protection (private IP blocking, DNS pinning).
//! - SangDB / Lorelake: Deduplicating content-addressed chunk cache (O(1) transform reuse).
//! - Security: Timing-attack resistant HMAC-SHA256 URL authentication and key rotation.
//! - Options: Complete ImgProxy URL DSL parser (basic and advanced syntax).
//! - Pipeline: High-performance sovereign image transforms standing on fold/transcode.
//! - Service: HTTP request lifecycle with conditional 304 ETag support and metrics.

pub mod apeiron;
pub mod biota;
pub mod cache;
pub mod font;
pub mod options;
pub mod pipeline;
pub mod security;
pub mod service;

pub use apeiron::{ApeironBuffer, ImageFormat};
pub use biota::{BiotaConfig, BiotaFetcher};
pub use cache::LorelakeMediaCache;
pub use options::{ParsedRequest, ProcessingOptions, ResizeType, GravityType};
pub use security::{SecurityChecker, SecurityConfig, KeySaltPair};
pub use service::{MediaProxyService, ProxyMetrics};
