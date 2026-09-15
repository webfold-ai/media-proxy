//! Cryptographic authentication and signature verification.
//!
//! Provides HMAC-SHA256 URL signature checking with timing-attack resistance,
//! key and salt rotation, signature truncation, and expiration validation,
//! 100% compatible with imgproxy cryptographic specifications.

use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SecurityError {
    #[error("Missing signature in URL path")]
    MissingSignature,
    #[error("Invalid signature encoding")]
    InvalidSignatureEncoding,
    #[error("Signature does not match expected HMAC")]
    SignatureMismatch,
    #[error("Signature has expired at {expired_at}, current time {current_time}")]
    SignatureExpired { expired_at: u64, current_time: u64 },
    #[error("Unsigned access is disabled")]
    UnsignedDisabled,
    #[error("Malformed signature: {0}")]
    MalformedSignature(String),
    #[error("Unauthorized: invalid or missing bearer authorization token")]
    Unauthorized,
    #[error("Failed to decrypt URL: {0}")]
    DecryptionError(String),
    #[error("No AES key configured for URL decryption")]
    MissingAesKey,
}

/// A key and salt pair for HMAC-SHA256 URL signing.
#[derive(Debug, Clone)]
pub struct KeySaltPair {
    pub key: Vec<u8>,
    pub salt: Vec<u8>,
}

/// Security configuration.
#[derive(Debug, Clone, Default)]
pub struct SecurityConfig {
    /// Configured (key, salt) pairs.
    pub key_salts: Vec<KeySaltPair>,
    /// Expected signature size in bytes (default: 32 for full SHA-256).
    pub signature_size: usize,
    /// Allow `/unsafe/` URLs when key_salts is empty or explicitly allowed.
    pub allow_unsigned: bool,
    /// Pre-approved trusted signatures.
    pub trusted_signatures: Vec<String>,
    /// Optional AES key for URL decryption.
    pub aes_key: Option<Vec<u8>>,
    /// Optional secret authorization token (Bearer auth).
    pub secret_token: Option<String>,
}

impl SecurityConfig {
    pub fn new() -> Self {
        Self {
            key_salts: Vec::new(),
            signature_size: 32,
            allow_unsigned: false,
            trusted_signatures: Vec::new(),
            aes_key: None,
            secret_token: None,
        }
    }

    pub fn with_key_salt(mut self, key: &[u8], salt: &[u8]) -> Self {
        self.key_salts.push(KeySaltPair {
            key: key.to_vec(),
            salt: salt.to_vec(),
        });
        self
    }
}

/// Security checker for URL signatures.
#[derive(Debug, Clone)]
pub struct SecurityChecker {
    config: SecurityConfig,
}

impl SecurityChecker {
    pub fn new(config: SecurityConfig) -> Self {
        Self { config }
    }

    /// Verify the signature against the path component.
    ///
    /// The path passed here is the portion after the signature, e.g.
    /// `rs:fill:300:400/plain/http://example.com/image.jpg` or `/asd`.
    pub fn verify_signature(&self, signature: &str, path: &str) -> Result<(), SecurityError> {
        // Unsigned mode check
        if self.config.key_salts.is_empty() {
            if signature.contains(':') {
                return Err(SecurityError::MalformedSignature("Colon not allowed in signature".to_string()));
            }
            return Ok(());
        }

        if signature == "unsafe" {
            if self.config.allow_unsigned {
                return Ok(());
            } else {
                return Err(SecurityError::UnsignedDisabled);
            }
        }

        // Check trusted signatures
        if self.config.trusted_signatures.iter().any(|s| s == signature) {
            return Ok(());
        }

        if path.is_empty() {
            return Err(SecurityError::SignatureMismatch);
        }

        // Decode URL-safe base64 signature
        use base64::Engine;
        let provided_mac = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(signature.trim_end_matches('='))
            .map_err(|_| SecurityError::InvalidSignatureEncoding)?;

        // Try every configured (key, salt) pair
        for pair in &self.config.key_salts {
            let expected_mac = compute_signature(path, &pair.key, &pair.salt, self.config.signature_size);
            if timing_safe_eq(&provided_mac, &expected_mac) {
                return Ok(());
            }
        }

        Err(SecurityError::SignatureMismatch)
    }

    /// Verify an expiration timestamp against the current Unix time.
    pub fn verify_expiration(&self, expires_at: Option<u64>) -> Result<(), SecurityError> {
        if let Some(exp) = expires_at {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();

            if now > exp {
                return Err(SecurityError::SignatureExpired {
                    expired_at: exp,
                    current_time: now,
                });
            }
        }
        Ok(())
    }

    /// Verify client authorization token (Bearer authentication).
    pub fn verify_auth_token(&self, auth_header: Option<&str>) -> Result<(), SecurityError> {
        let Some(ref expected_token) = self.config.secret_token else {
            return Ok(());
        };

        let Some(hdr) = auth_header else {
            return Err(SecurityError::Unauthorized);
        };

        let token = if let Some(stripped) = hdr.strip_prefix("Bearer ") {
            stripped
        } else if let Some(stripped) = hdr.strip_prefix("bearer ") {
            stripped
        } else {
            return Err(SecurityError::Unauthorized);
        };

        if timing_safe_eq(token.as_bytes(), expected_token.as_bytes()) {
            Ok(())
        } else {
            Err(SecurityError::Unauthorized)
        }
    }

    /// Decrypt an encrypted source URL.
    ///
    /// ImgProxy encrypted URL format:
    /// Base64URL-encoded string representing `[16-byte IV] || [AES-CBC-encrypted URL with PKCS#7 padding]`.
    pub fn decrypt_url(&self, encrypted_b64: &str) -> Result<String, SecurityError> {
        let key = self.config.aes_key.as_ref().ok_or(SecurityError::MissingAesKey)?;

        use base64::Engine;
        // Strip any trailing file extensions that may have been appended to the encrypted string
        let clean_b64 = match encrypted_b64.split_once('.') {
            Some((b64, _ext)) => b64,
            None => encrypted_b64,
        };

        let raw_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(clean_b64.trim_end_matches('='))
            .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(clean_b64))
            .or_else(|_| base64::engine::general_purpose::STANDARD.decode(clean_b64))
            .map_err(|e| SecurityError::DecryptionError(format!("Invalid base64 encoding: {}", e)))?;

        if raw_bytes.len() < 32 || raw_bytes.len() % 16 != 0 {
            return Err(SecurityError::DecryptionError(
                "Invalid ciphertext length: must be at least 32 bytes and multiple of 16".to_string(),
            ));
        }

        let mut iv = [0u8; 16];
        iv.copy_from_slice(&raw_bytes[0..16]);
        let ciphertext = &raw_bytes[16..];

        let decrypted_bytes = if key.len() == 16 {
            let mut key_arr = [0u8; 16];
            key_arr.copy_from_slice(key);
            hashtrinity::crypto::aes_cbc::aes128_cbc_decrypt(&key_arr, &iv, ciphertext)
        } else if key.len() == 32 {
            let mut key_arr = [0u8; 32];
            key_arr.copy_from_slice(key);
            hashtrinity::crypto::aes_cbc::aes256_cbc_decrypt(&key_arr, &iv, ciphertext)
        } else {
            return Err(SecurityError::DecryptionError(
                format!("Unsupported AES key size: {} bytes (expected 16 or 32)", key.len()),
            ));
        };

        let pt = decrypted_bytes.ok_or_else(|| {
            SecurityError::DecryptionError("PKCS#7 padding validation or decryption failed".to_string())
        })?;

        String::from_utf8(pt)
            .map_err(|e| SecurityError::DecryptionError(format!("Decrypted data is not valid UTF-8: {}", e)))
    }
}

/// Compute the HMAC-SHA256 signature for a path given key and salt.
///
/// ImgProxy protocol:
/// 1. Start HMAC-SHA256 with key.
/// 2. Write salt.
/// 3. If path does not start with '/', write '/'.
/// 4. Write path.
/// 5. Digest and truncate if signature_size < 32.
pub fn compute_signature(path: &str, key: &[u8], salt: &[u8], signature_size: usize) -> Vec<u8> {
    let mut msg = Vec::with_capacity(salt.len() + 1 + path.len());
    msg.extend_from_slice(salt);
    if !path.starts_with('/') {
        msg.push(b'/');
    }
    msg.extend_from_slice(path.as_bytes());

    let full = hashtrinity::crypto::hmac_sha256(key, &msg);

    let sig_size = if signature_size > 0 && signature_size < full.len() {
        signature_size
    } else {
        full.len()
    };

    full[..sig_size].to_vec()
}

/// Generate the URL-safe base64 signature string for a path.
pub fn generate_signature_string(path: &str, key: &[u8], salt: &[u8], signature_size: usize) -> String {
    use base64::Engine;
    let mac = compute_signature(path, key, salt, signature_size);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&mac)
}

/// Constant-time byte equality check to prevent timing attacks.
pub fn timing_safe_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_imgproxy_exact_test_vectors() {
        // Vector from imgproxy/security/signature_test.go:
        // Key: "test-key", Salt: "test-salt", Path: "asd"
        // Expected full signature: "oWaL7QoW5TsgbuiS9-5-DI8S3Ibbo1gdB2SteJh3a20"
        let key = b"test-key";
        let salt = b"test-salt";
        let path = "asd";

        let sig = generate_signature_string(path, key, salt, 32);
        assert_eq!(sig, "oWaL7QoW5TsgbuiS9-5-DI8S3Ibbo1gdB2SteJh3a20");

        let mut config = SecurityConfig::new();
        config.key_salts.push(KeySaltPair {
            key: key.to_vec(),
            salt: salt.to_vec(),
        });
        let checker = SecurityChecker::new(config);

        assert!(checker.verify_signature(&sig, path).is_ok());
        assert!(checker.verify_signature(&sig, "/asd").is_ok());
        assert!(checker.verify_signature("wrongsig", path).is_err());
        assert!(checker.verify_signature(&sig, "otherpath").is_err());
    }

    #[test]
    fn test_truncated_signature_vector() {
        // Truncated to 8 bytes: "oWaL7QoW5Ts"
        let key = b"test-key";
        let salt = b"test-salt";
        let path = "asd";

        let sig = generate_signature_string(path, key, salt, 8);
        assert_eq!(sig, "oWaL7QoW5Ts");

        let mut config = SecurityConfig::new();
        config.signature_size = 8;
        config.key_salts.push(KeySaltPair {
            key: key.to_vec(),
            salt: salt.to_vec(),
        });
        let checker = SecurityChecker::new(config);

        assert!(checker.verify_signature(&sig, path).is_ok());
    }

    #[test]
    fn test_multiple_key_pairs() {
        let key1 = b"test-key";
        let salt1 = b"test-salt";
        let key2 = b"test-key2";
        let salt2 = b"test-salt2";
        let path = "asd";

        let sig1 = generate_signature_string(path, key1, salt1, 32);
        let sig2 = generate_signature_string(path, key2, salt2, 32);
        assert_eq!(sig2, "jYz1UZ7j1BCdSzH3pZhaYf0iuz0vusoOTdqJsUT6WXI");

        let mut config = SecurityConfig::new();
        config.key_salts.push(KeySaltPair {
            key: key1.to_vec(),
            salt: salt1.to_vec(),
        });
        config.key_salts.push(KeySaltPair {
            key: key2.to_vec(),
            salt: salt2.to_vec(),
        });
        let checker = SecurityChecker::new(config);

        assert!(checker.verify_signature(&sig1, path).is_ok());
        assert!(checker.verify_signature(&sig2, path).is_ok());
    }

    #[test]
    fn test_verify_auth_token() {
        let mut config = SecurityConfig::new();
        config.secret_token = Some("secret123".to_string());
        let checker = SecurityChecker::new(config);

        assert!(checker.verify_auth_token(Some("Bearer secret123")).is_ok());
        assert!(checker.verify_auth_token(Some("bearer secret123")).is_ok());
        assert!(checker.verify_auth_token(Some("Bearer wrong")).is_err());
        assert!(checker.verify_auth_token(Some("Token secret123")).is_err());
        assert!(checker.verify_auth_token(None).is_err());

        // When no secret token configured, all requests pass
        let unauth_checker = SecurityChecker::new(SecurityConfig::new());
        assert!(unauth_checker.verify_auth_token(None).is_ok());
        assert!(unauth_checker.verify_auth_token(Some("Bearer anything")).is_ok());
    }

    #[test]
    fn test_decrypt_url_roundtrip() {
        use base64::Engine;

        let key: [u8; 32] = [42u8; 32];
        let iv: [u8; 16] = [7u8; 16];
        let target_url = "http://example.com/images/nature.jpg";

        let ciphertext = hashtrinity::crypto::aes_cbc::aes256_cbc_encrypt(&key, &iv, target_url.as_bytes());
        let mut combined = Vec::with_capacity(16 + ciphertext.len());
        combined.extend_from_slice(&iv);
        combined.extend_from_slice(&ciphertext);

        let enc_b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&combined);

        let mut config = SecurityConfig::new();
        config.aes_key = Some(key.to_vec());
        let checker = SecurityChecker::new(config);

        let decrypted = checker.decrypt_url(&enc_b64).expect("decryption should succeed");
        assert_eq!(decrypted, target_url);

        // Also test with extension appended
        let enc_with_ext = format!("{}.webp", enc_b64);
        let decrypted_with_ext = checker.decrypt_url(&enc_with_ext).expect("decryption with ext should succeed");
        assert_eq!(decrypted_with_ext, target_url);
    }
}
