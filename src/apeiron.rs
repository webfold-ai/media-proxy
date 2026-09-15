//! Apeiron: The primordial, unformed media byte substrate.
//!
//! In the Sanguine ontology (proof/Substrate/Algebra/Trinity/Apeiron.lean), Apeiron
//! represents the boundless, formless raw input before geometric interpretation,
//! color spaces, or transcode pipelines are applied.
//!
//! Here, `ApeironBuffer` holds verified raw media bytes, establishes content-addressable
//! BLAKE3 identity, and inspects magic byte headers for sovereign format dispatch.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ApeironError {
    #[error("Source data exceeds maximum allowed size ({actual} bytes > {max} bytes)")]
    ExceedsMaxSourceSize { actual: usize, max: usize },
    #[error("Empty media buffer")]
    EmptyBuffer,
}

/// Known media format detected from magic bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    WebP,
    Gif,
    Svg,
    H264,
    Mp4,
    Avif,
    Heic,
    Unknown,
}

impl ImageFormat {
    pub fn mime_type(&self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::WebP => "image/webp",
            Self::Gif => "image/gif",
            Self::Svg => "image/svg+xml",
            Self::H264 => "video/h264",
            Self::Mp4 => "video/mp4",
            Self::Avif => "image/avif",
            Self::Heic => "image/heic",
            Self::Unknown => "application/octet-stream",
        }
    }

    pub fn extension(&self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
            Self::Gif => "gif",
            Self::Svg => "svg",
            Self::H264 => "h264",
            Self::Mp4 => "mp4",
            Self::Avif => "avif",
            Self::Heic => "heic",
            Self::Unknown => "bin",
        }
    }

    pub fn from_ext(ext: &str) -> Self {
        match ext.to_ascii_lowercase().as_str() {
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            "webp" => Self::WebP,
            "gif" => Self::Gif,
            "svg" => Self::Svg,
            "h264" | "264" => Self::H264,
            "mp4" | "m4v" => Self::Mp4,
            "avif" => Self::Avif,
            "heic" | "heif" => Self::Heic,
            _ => Self::Unknown,
        }
    }
}

/// An unformed, content-addressed media buffer.
#[derive(Debug, Clone)]
pub struct ApeironBuffer {
    /// Raw uninterpreted bytes.
    bytes: Vec<u8>,
    /// BLAKE3 256-bit hash of the unformed bytes.
    id: [u8; 32],
    /// Hex-encoded BLAKE3 hash.
    id_hex: String,
    /// Format identified via magic byte prefix.
    format: ImageFormat,
}

impl ApeironBuffer {
    /// Ingest raw bytes into an ApeironBuffer, enforcing an optional max size.
    pub fn ingest(bytes: Vec<u8>, max_size: Option<usize>) -> Result<Self, ApeironError> {
        if bytes.is_empty() {
            return Err(ApeironError::EmptyBuffer);
        }
        if let Some(max) = max_size {
            if bytes.len() > max {
                return Err(ApeironError::ExceedsMaxSourceSize {
                    actual: bytes.len(),
                    max,
                });
            }
        }

        let hash = blake3::hash(&bytes);
        let id = *hash.as_bytes();
        let id_hex = hash.to_hex().to_string();
        let format = detect_magic_format(&bytes);

        Ok(Self {
            bytes,
            id,
            id_hex,
            format,
        })
    }

    /// Access the raw bytes.
    #[inline]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Consume into owned bytes.
    #[inline]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Length in bytes.
    #[inline]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// BLAKE3 256-bit content digest.
    #[inline]
    pub fn id(&self) -> &[u8; 32] {
        &self.id
    }

    /// Hex string representation of the BLAKE3 hash.
    #[inline]
    pub fn id_hex(&self) -> &str {
        &self.id_hex
    }

    /// Detected format.
    #[inline]
    pub fn format(&self) -> ImageFormat {
        self.format
    }
}

/// Detect image format by inspecting leading magic bytes.
pub fn detect_magic_format(data: &[u8]) -> ImageFormat {
    if data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        ImageFormat::Png
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        ImageFormat::Jpeg
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        ImageFormat::WebP
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        ImageFormat::Gif
    } else if data.len() >= 4 && (data.starts_with(b"<svg") || data.starts_with(b"<?xml")) {
        ImageFormat::Svg
    } else if data.starts_with(&[0x00, 0x00, 0x00, 0x01]) || data.starts_with(&[0x00, 0x00, 0x01]) {
        ImageFormat::H264
    } else if data.len() >= 12 && &data[4..8] == b"ftyp" {
        let brand = &data[8..12];
        if brand == b"avif" || brand == b"avis" {
            ImageFormat::Avif
        } else if brand == b"heic" || brand == b"heix" || brand == b"mif1" {
            ImageFormat::Heic
        } else {
            ImageFormat::Mp4
        }
    } else {
        ImageFormat::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_magic_detection() {
        assert_eq!(detect_magic_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0]), ImageFormat::Png);
        assert_eq!(detect_magic_format(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 16]), ImageFormat::Jpeg);
        assert_eq!(detect_magic_format(b"RIFF\x00\x00\x00\x00WEBPVP8 "), ImageFormat::WebP);
        assert_eq!(detect_magic_format(b"GIF89a\x01\x00\x01\x00"), ImageFormat::Gif);
        assert_eq!(detect_magic_format(b"<svg xmlns=\"...\">"), ImageFormat::Svg);
    }

    #[test]
    fn test_apeiron_ingest_and_hash() {
        let data = b"hello image bytes".to_vec();
        let apeiron = ApeironBuffer::ingest(data.clone(), Some(1024)).unwrap();
        assert_eq!(apeiron.len(), data.len());
        assert_eq!(apeiron.id_hex(), blake3::hash(&data).to_hex().as_str());
    }

    #[test]
    fn test_apeiron_max_size_exceeded() {
        let data = vec![0u8; 100];
        let err = ApeironBuffer::ingest(data, Some(50)).unwrap_err();
        match err {
            ApeironError::ExceedsMaxSourceSize { actual, max } => {
                assert_eq!(actual, 100);
                assert_eq!(max, 50);
            }
            _ => panic!("unexpected error"),
        }
    }
}
