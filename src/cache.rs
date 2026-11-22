//! Content-addressed media caching standing on IotaDB / Lorelake.
//!
//! Every transformed media asset is chunked, content-deduplicated, and stored
//! in Lorelake under a deterministic BLAKE3 key derived from the Apeiron source digest,
//! canonical transform DSL, and target format.
//!
//! Cache hits bypass decoding, resizing, and encoding entirely, returning
//! chunk-reassembled bytes and the immutable Lorelake version hash as the HTTP ETag.

use bedrock::iotadb::Lorelake;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::apeiron::ImageFormat;

/// Thread-safe wrapper over IotaDB / Lorelake for media deduplication and caching.
#[derive(Clone)]
pub struct LorelakeMediaCache {
    lake: Arc<RwLock<Lorelake>>,
}

impl LorelakeMediaCache {
    /// Initialize Lorelake with default chunk boundaries: 4 KiB min, 16 KiB avg, 64 KiB max.
    pub fn new() -> Self {
        let lake = Lorelake::new(4096, 16384, 65536);
        Self {
            lake: Arc::new(RwLock::new(lake)),
        }
    }

    /// Compute the deterministic cache key for a transform operation.
    pub fn compute_key(apeiron_id: &[u8; 32], canonical_dsl: &str, target_format: ImageFormat) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(apeiron_id);
        hasher.update(b":");
        hasher.update(canonical_dsl.as_bytes());
        hasher.update(b":");
        hasher.update(target_format.extension().as_bytes());
        hasher.finalize().to_hex().to_string()
    }

    /// Retrieve an asset from Lorelake cache by key.
    ///
    /// Returns `Some((bytes, version_hash))` on cache HIT, or `None` on cache MISS.
    pub async fn get(&self, cache_key: &str) -> Option<(Vec<u8>, String)> {
        let lake = self.lake.read().await;
        let ref_name = format!("media/{}", cache_key);
        let version_hash = lake.resolve_ref(&ref_name)?;
        let bytes = lake.checkout(&version_hash)?;
        Some((bytes, version_hash))
    }

    /// Store transformed media bytes in Lorelake under the specified cache key.
    ///
    /// Returns the new immutable version hash (suitable for ETag).
    pub async fn put(&self, cache_key: &str, data: &[u8]) -> String {
        let mut lake = self.lake.write().await;
        let ref_name = format!("media/{}", cache_key);
        lake.commit(&ref_name, data)
    }
}

impl Default for LorelakeMediaCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_lorelake_cache_roundtrip() {
        let cache = LorelakeMediaCache::new();
        let apeiron_id = [7u8; 32];
        let dsl = "rt:Fit|w:200|h:200";
        let fmt = ImageFormat::WebP;

        let key = LorelakeMediaCache::compute_key(&apeiron_id, dsl, fmt);

        // Verify initial miss
        assert!(cache.get(&key).await.is_none());

        // Put asset
        let payload = b"simulated encoded webp bytes".to_vec();
        let version = cache.put(&key, &payload).await;
        assert!(!version.is_empty());

        // Verify cache hit
        let (cached_bytes, cached_version) = cache.get(&key).await.expect("cache hit");
        assert_eq!(cached_bytes, payload);
        assert_eq!(cached_version, version);
    }
}
