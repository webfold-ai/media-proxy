use bytes::Bytes;
use http::{header, Method, Request, StatusCode};
use tas_media_proxy::apeiron::{ApeironBuffer, ImageFormat};
use tas_media_proxy::biota::BiotaConfig;
use tas_media_proxy::options::{GravityType, ProcessingOptions, ResizeType};
use tas_media_proxy::pipeline::process_media;
use tas_media_proxy::security::{generate_signature_string, KeySaltPair, SecurityConfig};
use tas_media_proxy::service::MediaProxyService;

/// Helper to create a synthetic RGBA image and encode to PNG
fn make_test_png(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let r = ((x * 255) / width) as u8;
            let g = ((y * 255) / height) as u8;
            let b = (((x + y) * 255) / (width + height)) as u8;
            let a = 255u8;
            pixels.extend_from_slice(&[r, g, b, a]);
        }
    }
    transcode::png::encode(width, height, &pixels, false).expect("encode test png")
}

#[test]
fn test_pipeline_transforms_end_to_end() {
    let png_bytes = make_test_png(200, 100);
    let apeiron = ApeironBuffer::ingest(png_bytes, None).expect("apeiron ingest");

    // 1. Resize to fit 100x100, blur 2.0, sharpen 1.0, convert to WebP
    let mut opts = ProcessingOptions::new();
    opts.resize_type = ResizeType::Fit;
    opts.width = 100;
    opts.height = 100;
    opts.blur = 2.0;
    opts.sharpen = 1.0;
    opts.target_format = Some(ImageFormat::WebP);

    let (output_webp, format_webp) = process_media(&apeiron, &opts, None).expect("process media webp");
    assert_eq!(format_webp, ImageFormat::WebP);
    assert!(!output_webp.is_empty());
    assert_eq!(&output_webp[0..4], b"RIFF");
    assert_eq!(&output_webp[8..12], b"WEBP");

    // 2. Resize to fill 50x50 with smart gravity, rotate 90 deg, convert to JPEG
    let mut opts_jpg = ProcessingOptions::new();
    opts_jpg.resize_type = ResizeType::Fill;
    opts_jpg.width = 50;
    opts_jpg.height = 50;
    opts_jpg.gravity = GravityType::Smart;
    opts_jpg.rotate = 90;
    opts_jpg.target_format = Some(ImageFormat::Jpeg);

    let (output_jpg, format_jpg) = process_media(&apeiron, &opts_jpg, None).expect("process media jpg");
    assert_eq!(format_jpg, ImageFormat::Jpeg);
    assert!(!output_jpg.is_empty());
    assert_eq!(&output_jpg[0..3], &[0xFF, 0xD8, 0xFF]);
}

#[tokio::test]
async fn test_service_lorelake_cache_hit_and_conditional_304() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let test_img_path = temp_dir.path().join("sample.png");
    let png_bytes = make_test_png(120, 80);
    tokio::fs::write(&test_img_path, &png_bytes)
        .await
        .expect("write sample.png");

    let key = b"secret-key";
    let salt = b"secret-salt";

    let mut sec = SecurityConfig::new();
    sec.key_salts.push(KeySaltPair {
        key: key.to_vec(),
        salt: salt.to_vec(),
    });

    let biota = BiotaConfig {
        allow_local_fs: true,
        local_fs_root: Some(temp_dir.path().to_path_buf()),
        block_private_networks: false,
        ..Default::default()
    };

    let service = MediaProxyService::new(sec, biota).expect("create service");

    let file_url = format!("local://{}", test_img_path.display());
    let path_to_sign = format!("rs:fit:60:40/f:webp/plain/{}", file_url);
    let signature = generate_signature_string(&path_to_sign, key, salt, 32);

    let full_uri = format!("/{}/{}", signature, path_to_sign);

    // First request: Cache MISS
    let req1 = Request::builder()
        .method(Method::GET)
        .uri(&full_uri)
        .body(Bytes::new())
        .unwrap();

    let resp1 = service.handle_request(req1).await;
    assert_eq!(resp1.status(), StatusCode::OK);
    assert_eq!(resp1.headers().get("X-Cache").unwrap(), "MISS");
    assert_eq!(resp1.headers().get(header::CONTENT_TYPE).unwrap(), "image/webp");

    let etag = resp1
        .headers()
        .get(header::ETAG)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(!etag.is_empty());
    assert_eq!(service.metrics().cache_misses.load(std::sync::atomic::Ordering::Relaxed), 1);
    assert_eq!(service.metrics().cache_hits.load(std::sync::atomic::Ordering::Relaxed), 0);

    // Second request: Cache HIT from Lorelake!
    let req2 = Request::builder()
        .method(Method::GET)
        .uri(&full_uri)
        .body(Bytes::new())
        .unwrap();

    let resp2 = service.handle_request(req2).await;
    assert_eq!(resp2.status(), StatusCode::OK);
    assert_eq!(resp2.headers().get("X-Cache").unwrap(), "HIT");
    let etag2 = resp2.headers().get(header::ETAG).unwrap().to_str().unwrap();
    assert_eq!(etag2, etag);
    assert_eq!(service.metrics().cache_hits.load(std::sync::atomic::Ordering::Relaxed), 1);

    // Third request: Conditional 304 Not Modified with If-None-Match
    let req3 = Request::builder()
        .method(Method::GET)
        .uri(&full_uri)
        .header(header::IF_NONE_MATCH, &etag)
        .body(Bytes::new())
        .unwrap();

    let resp3 = service.handle_request(req3).await;
    assert_eq!(resp3.status(), StatusCode::NOT_MODIFIED);
    assert!(resp3.body().is_empty());
}

#[tokio::test]
async fn test_high_resolution_div2k_simulation() {
    // 2K resolution image simulation: 2040 x 1356 (exact DIV2K aspect and scale)
    let png_2k = make_test_png(2040, 1356);
    let apeiron = ApeironBuffer::ingest(png_2k, None).expect("apeiron 2k ingest");
    assert_eq!(apeiron.format(), ImageFormat::Png);

    // Downscale to standard 512x512 benchmark tile
    let mut opts = ProcessingOptions::new();
    opts.resize_type = ResizeType::Fit;
    opts.width = 512;
    opts.height = 512;
    opts.quality = Some(80);
    opts.target_format = Some(ImageFormat::Jpeg);

    let start = std::time::Instant::now();
    let (output_jpg, format) = process_media(&apeiron, &opts, None).expect("process 2k media");
    let elapsed = start.elapsed();

    assert_eq!(format, ImageFormat::Jpeg);
    assert!(!output_jpg.is_empty());
    println!("2K -> 512x512 JPEG transform latency: {:?}", elapsed);
}
