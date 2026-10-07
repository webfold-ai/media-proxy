//! Sovereign media processing pipeline standing on fold/transcode.
//!
//! Executes decoding, high-performance resizing, smart gravity cropping,
//! rotation, flipping, convolution filters (blur/sharpen), pixelation,
//! background flattening, canvas extension/padding, watermark compositing,
//! and sovereign encoding (PNG, JPEG, WebP) with max_bytes budget enforcement.

use thiserror::Error;
use transcode::png::Image;

use crate::apeiron::{ApeironBuffer, ImageFormat};
use crate::font::render_text_watermark;
use crate::options::{
    Color, ColorizeOptions, DuotoneOptions, ExtendAspectRatioOptions, GravityType, Padding,
    ProcessingOptions, ResizeType, ResizingAlgorithm, TrimOptions, WatermarkOptions,
};

fn clone_image(img: &Image) -> Image {
    Image {
        width: img.width,
        height: img.height,
        pixels: img.pixels.clone(),
    }
}

#[derive(Debug, Error)]
pub enum PipelineError {
    #[error("Image decode failed: {0}")]
    DecodeFailed(String),
    #[error("Image encode failed: {0}")]
    EncodeFailed(String),
    #[error("Unsupported target format: {0:?}")]
    UnsupportedFormat(ImageFormat),
    #[error("Processed image exceeds max_bytes limit ({0} bytes)")]
    MaxBytesExceeded(usize),
}

/// Execute the media transformation pipeline according to parsed options.
pub fn process_media(
    apeiron: &ApeironBuffer,
    options: &ProcessingOptions,
    watermark_apeiron: Option<&ApeironBuffer>,
) -> Result<(Vec<u8>, ImageFormat), PipelineError> {
    // 1. Raw bypass check
    if options.raw {
        return Ok((apeiron.bytes().to_vec(), apeiron.format()));
    }

    // 2. Skip processing format check
    if options.skip_processing_formats.contains(&apeiron.format()) {
        return Ok((apeiron.bytes().to_vec(), apeiron.format()));
    }

    // 3. Decode source media into canonical RGBA8 Image
    //
    // For a plain JPEG resize/thumbnail (the common case, and the case the original cold-path
    // benchmark measured — bench/tas-media-proxy-cold-hot-2026-09-20.md in webfold-bench found
    // this path 2.6x slower than upstream imgproxy on first-touch requests), decode straight at
    // the resolution the request actually needs via `decode_scaled` (DCT-domain half-scale —
    // see transcode's jpeg.rs `idct4x4_half`) instead of always paying full-resolution decode
    // cost before immediately throwing most of it away in `apply_resize`. Gated narrowly and
    // conservatively: only when there is no operation that needs original-pixel-space
    // coordinates (crop/trim/watermark/padding/extend all reference absolute offsets that a
    // reduced decode would silently misplace), and only when the source is at least 2x the
    // target in both dimensions (so this is always a downscale-then-maybe-small-further-resize,
    // never an upscale — `enlarge` semantics stay exactly as before).
    let can_fast_decode = options.crop.is_none()
        && options.trim.is_none()
        && options.watermark.is_none()
        && options.watermark_text.is_none()
        && options.padding.is_none()
        && options.extend_aspect_ratio.is_none()
        && apeiron.format() != ImageFormat::Mp4
        && apeiron.format() != ImageFormat::H264;
    let fast_decode_denom = if can_fast_decode {
        let target_w = (options.width as f32 * options.dpr * options.zoom.0).round() as u32;
        let target_h = (options.height as f32 * options.dpr * options.zoom.1).round() as u32;
        transcode::jpeg::peek_dimensions(apeiron.bytes()).and_then(|(sw, sh)| {
            if target_w > 0
                && target_h > 0
                && sw >= target_w.saturating_mul(2)
                && sh >= target_h.saturating_mul(2)
            {
                Some(2usize)
            } else {
                None
            }
        })
    } else {
        None
    };

    let mut img = match apeiron.format() {
        ImageFormat::Jpeg if fast_decode_denom.is_some() => {
            transcode::jpeg::decode_scaled(apeiron.bytes(), fast_decode_denom.unwrap())
                .map_err(PipelineError::DecodeFailed)?
        }
        ImageFormat::Mp4 => {
            let mut frames = transcode::mp4::decode_rgba_h264_mp4(apeiron.bytes())
                .map_err(|e| PipelineError::DecodeFailed(e))?;
            if frames.is_empty() {
                return Err(PipelineError::DecodeFailed("MP4 stream has no video frames".to_string()));
            }
            let idx = if let Some(sec) = options.video_thumbnail_second {
                let target_idx = (sec * 30.0).round() as usize;
                target_idx.min(frames.len() - 1)
            } else {
                0
            };
            frames.swap_remove(idx)
        }
        ImageFormat::H264 => {
            let mut frames = transcode::h264_decode::decode(apeiron.bytes())
                .map_err(|e| PipelineError::DecodeFailed(e))?;
            if frames.is_empty() {
                return Err(PipelineError::DecodeFailed("H264 bitstream has no video frames".to_string()));
            }
            let idx = if let Some(sec) = options.video_thumbnail_second {
                let target_idx = (sec * 30.0).round() as usize;
                target_idx.min(frames.len() - 1)
            } else {
                0
            };
            frames.swap_remove(idx)
        }
        _ => {
            transcode::decode_image(apeiron.bytes())
                .map_err(|e| PipelineError::DecodeFailed(e))?
        }
    };

    // 3.1. EXIF Auto-rotation (if enabled)
    if options.auto_rotate {
        img = apply_auto_rotate(img, apeiron.bytes());
    }

    // 3.2. Auto-trim (if requested)
    if let Some(ref trim_opt) = options.trim {
        img = apply_trim(&img, trim_opt);
    }

    // 4. Crop if explicit crop option specified
    if let Some(ref crop_opt) = options.crop {
        img = apply_crop(&img, crop_opt.width, crop_opt.height, &crop_opt.gravity);
    }

    // 5. Rotation & Flip
    if options.rotate > 0 {
        img = apply_rotation(&img, options.rotate);
    }
    if options.flip_horizontal || options.flip_vertical {
        img = apply_flip(&img, options.flip_horizontal, options.flip_vertical);
    }

    // 6. Resizing & Smart Gravity
    let target_w = (options.width as f32 * options.dpr * options.zoom.0).round() as u32;
    let target_h = (options.height as f32 * options.dpr * options.zoom.1).round() as u32;

    if target_w > 0 || target_h > 0 {
        img = apply_resize(
            &img,
            options.resize_type,
            options.resizing_algorithm,
            target_w,
            target_h,
            options.min_width,
            options.min_height,
            options.enlarge,
            &options.gravity,
        );
    }

    // 7. Canvas Extension & Aspect Ratio Extension
    if let Some(ref exar) = options.extend_aspect_ratio {
        img = apply_extend_aspect_ratio(&img, exar, options.background);
    } else if options.extend && (target_w > img.width || target_h > img.height) {
        let ext_w = target_w.max(img.width);
        let ext_h = target_h.max(img.height);
        img = apply_extend(&img, ext_w, ext_h, &options.extend_gravity, options.background);
    }

    // 8. Padding
    if let Some(ref pad) = options.padding {
        img = apply_padding(&img, pad, options.background);
    }

    // 9. Filters: Blur, Sharpen, Pixelate, Unsharp Masking
    if options.blur > 0.0 {
        img = apply_blur(&img, options.blur);
    }
    if options.sharpen > 0.0 {
        img = apply_sharpen(&img, options.sharpen);
    }
    if let Some(ush) = options.unsharp_masking {
        if ush > 0.0 {
            img = apply_unsharp_masking(&img, ush);
        }
    }
    if options.pixelate > 1 {
        img = apply_pixelate(&img, options.pixelate);
    }

    // 9.1. Color Adjustments: Brightness, Contrast, Saturation
    if options.brightness.is_some() || options.contrast.is_some() || options.saturation.is_some() {
        img = apply_color_adjustments(&img, options.brightness, options.contrast, options.saturation);
    }

    // 9.2. Color Filters: Colorize, Duotone
    if let Some(ref cl) = options.colorize {
        img = apply_colorize(&img, cl);
    }
    if let Some(ref dt) = options.duotone {
        img = apply_duotone(&img, dt);
    }

    // 10. Watermark overlay (from image buffer or watermark text)
    if let Some(ref wm_opt) = options.watermark {
        if let Some(wm_buf) = watermark_apeiron {
            if let Ok(wm_img) = transcode::decode_image(wm_buf.bytes()) {
                img = apply_watermark(&img, &wm_img, wm_opt);
            }
        }
    }
    if let Some(ref text) = options.watermark_text {
        let wm_opt = options.watermark.clone().unwrap_or_default();
        let wm_img = render_text_watermark(text, 2);
        img = apply_watermark(&img, &wm_img, &wm_opt);
    }

    // 11. Determine target format
    let target_format = options.target_format.unwrap_or_else(|| {
        match apeiron.format() {
            ImageFormat::Png => ImageFormat::Png,
            ImageFormat::WebP => ImageFormat::WebP,
            _ => ImageFormat::Jpeg,
        }
    });

    // 12. Flatten background for JPEG (or when explicit background requested)
    if target_format == ImageFormat::Jpeg || options.background.is_some() {
        let bg_color = options.background.unwrap_or(Color {
            r: 255,
            g: 255,
            b: 255,
            a: 255,
        });
        flatten_background(&mut img, bg_color);
    }

    // 13. Encode to target format with max_bytes budget enforcement
    let encoded = encode_with_budget(&img, target_format, options.quality, options.max_bytes)?;

    Ok((encoded, target_format))
}

// ─────────────────────────────────────────────────────────────────────────────
// Resizing and Cropping
// ─────────────────────────────────────────────────────────────────────────────

fn resize_image(img: &Image, dst_w: u32, dst_h: u32, algorithm: ResizingAlgorithm) -> Image {
    match algorithm {
        ResizingAlgorithm::Nearest => {
            if dst_w == 0 || dst_h == 0 {
                return Image {
                    width: 0,
                    height: 0,
                    pixels: Vec::new(),
                };
            }
            let mut out = Vec::with_capacity((dst_w * dst_h * 4) as usize);
            for y in 0..dst_h {
                let src_y = (y * img.height) / dst_h;
                for x in 0..dst_w {
                    let src_x = (x * img.width) / dst_w;
                    let idx = ((src_y * img.width + src_x) * 4) as usize;
                    out.extend_from_slice(&img.pixels[idx..idx + 4]);
                }
            }
            Image {
                width: dst_w,
                height: dst_h,
                pixels: out,
            }
        }
        ResizingAlgorithm::Bilinear | ResizingAlgorithm::Lanczos3 | ResizingAlgorithm::Cubic => {
            transcode::resize::resize_area(img, dst_w, dst_h)
        }
    }
}

fn apply_resize(
    img: &Image,
    resize_type: ResizeType,
    algorithm: ResizingAlgorithm,
    mut dst_w: u32,
    mut dst_h: u32,
    min_w: u32,
    min_h: u32,
    enlarge: bool,
    gravity: &GravityType,
) -> Image {
    let src_w = img.width;
    let src_h = img.height;

    if src_w == 0 || src_h == 0 {
        return Image {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
    }

    // If one dimension is 0, infer preserving aspect ratio
    if dst_w == 0 && dst_h > 0 {
        dst_w = ((src_w as f64 * dst_h as f64) / src_h as f64).round().max(1.0) as u32;
    } else if dst_h == 0 && dst_w > 0 {
        dst_h = ((src_h as f64 * dst_w as f64) / src_w as f64).round().max(1.0) as u32;
    }

    // Apply min dimensions
    if min_w > 0 && dst_w < min_w {
        dst_w = min_w;
    }
    if min_h > 0 && dst_h < min_h {
        dst_h = min_h;
    }

    match resize_type {
        ResizeType::Force => {
            if !enlarge && (dst_w > src_w || dst_h > src_h) {
                dst_w = dst_w.min(src_w);
                dst_h = dst_h.min(src_h);
            }
            resize_image(img, dst_w, dst_h, algorithm)
        }
        ResizeType::Fit => {
            let scale_w = dst_w as f64 / src_w as f64;
            let scale_h = dst_h as f64 / src_h as f64;
            let mut scale = scale_w.min(scale_h);

            if !enlarge && scale > 1.0 {
                scale = 1.0;
            }

            let final_w = ((src_w as f64 * scale).round() as u32).max(1);
            let final_h = ((src_h as f64 * scale).round() as u32).max(1);

            resize_image(img, final_w, final_h, algorithm)
        }
        ResizeType::Fill | ResizeType::FillDown | ResizeType::Auto => {
            let scale_w = dst_w as f64 / src_w as f64;
            let scale_h = dst_h as f64 / src_h as f64;
            let mut scale = scale_w.max(scale_h);

            if (!enlarge || resize_type == ResizeType::FillDown) && scale > 1.0 {
                scale = 1.0;
            }

            let scaled_w = ((src_w as f64 * scale).round() as u32).max(1);
            let scaled_h = ((src_h as f64 * scale).round() as u32).max(1);

            let scaled_img = resize_image(img, scaled_w, scaled_h, algorithm);

            // Crop to final dimensions according to gravity
            let crop_w = dst_w.min(scaled_w);
            let crop_h = dst_h.min(scaled_h);
            apply_crop(&scaled_img, crop_w, crop_h, gravity)
        }
    }
}

fn apply_crop(img: &Image, crop_w: u32, crop_h: u32, gravity: &GravityType) -> Image {
    let crop_w = crop_w.min(img.width).max(1);
    let crop_h = crop_h.min(img.height).max(1);

    if crop_w == img.width && crop_h == img.height {
        return Image {
            width: img.width,
            height: img.height,
            pixels: img.pixels.clone(),
        };
    }

    let (x0, y0) = calculate_crop_offsets(img, crop_w, crop_h, gravity);

    let mut out = vec![0u8; (crop_w as usize) * (crop_h as usize) * 4];
    for dy in 0..crop_h {
        let src_y = y0 + dy;
        let src_start = ((src_y * img.width + x0) * 4) as usize;
        let src_end = src_start + (crop_w as usize) * 4;
        let dst_start = ((dy * crop_w) * 4) as usize;
        let dst_end = dst_start + (crop_w as usize) * 4;

        out[dst_start..dst_end].copy_from_slice(&img.pixels[src_start..src_end]);
    }

    Image {
        width: crop_w,
        height: crop_h,
        pixels: out,
    }
}

fn calculate_crop_offsets(img: &Image, crop_w: u32, crop_h: u32, gravity: &GravityType) -> (u32, u32) {
    let max_x = img.width - crop_w;
    let max_y = img.height - crop_h;

    match gravity {
        GravityType::Center => (max_x / 2, max_y / 2),
        GravityType::North => (max_x / 2, 0),
        GravityType::South => (max_x / 2, max_y),
        GravityType::West => (0, max_y / 2),
        GravityType::East => (max_x, max_y / 2),
        GravityType::NorthWest => (0, 0),
        GravityType::NorthEast => (max_x, 0),
        GravityType::SouthWest => (0, max_y),
        GravityType::SouthEast => (max_x, max_y),
        GravityType::FocalPoint { x, y } => {
            let center_x = (img.width as f32 * x) as i32;
            let center_y = (img.height as f32 * y) as i32;
            let x0 = (center_x - (crop_w as i32 / 2)).clamp(0, max_x as i32) as u32;
            let y0 = (center_y - (crop_h as i32 / 2)).clamp(0, max_y as i32) as u32;
            (x0, y0)
        }
        GravityType::Smart => calculate_smart_gravity_offset(img, crop_w, crop_h),
    }
}

/// Smart gravity: computes high-frequency gradient variance across the image to locate the visual focus centroid.
fn calculate_smart_gravity_offset(img: &Image, crop_w: u32, crop_h: u32) -> (u32, u32) {
    let max_x = img.width.saturating_sub(crop_w);
    let max_y = img.height.saturating_sub(crop_h);

    if max_x == 0 && max_y == 0 {
        return (0, 0);
    }

    // Step across image to sample energy (gradient variance)
    let step_x = (img.width / 64).max(1);
    let step_y = (img.height / 64).max(1);

    let mut sum_energy = 0.0;
    let mut weighted_x = 0.0;
    let mut weighted_y = 0.0;

    for y in (step_y..img.height.saturating_sub(step_y)).step_by(step_y as usize) {
        for x in (step_x..img.width.saturating_sub(step_x)).step_by(step_x as usize) {
            let idx = ((y * img.width + x) * 4) as usize;
            let idx_r = ((y * img.width + x + step_x) * 4) as usize;
            let idx_b = (((y + step_y) * img.width + x) * 4) as usize;

            let lum_c = img.pixels[idx] as f64 * 0.299 + img.pixels[idx + 1] as f64 * 0.587 + img.pixels[idx + 2] as f64 * 0.114;
            let lum_r = img.pixels[idx_r] as f64 * 0.299 + img.pixels[idx_r + 1] as f64 * 0.587 + img.pixels[idx_r + 2] as f64 * 0.114;
            let lum_b = img.pixels[idx_b] as f64 * 0.299 + img.pixels[idx_b + 1] as f64 * 0.587 + img.pixels[idx_b + 2] as f64 * 0.114;

            let energy = (lum_r - lum_c).abs() + (lum_b - lum_c).abs();
            if energy > 10.0 {
                sum_energy += energy;
                weighted_x += (x as f64) * energy;
                weighted_y += (y as f64) * energy;
            }
        }
    }

    if sum_energy > 0.0 {
        let cx = (weighted_x / sum_energy).round() as i32;
        let cy = (weighted_y / sum_energy).round() as i32;
        let x0 = (cx - (crop_w as i32 / 2)).clamp(0, max_x as i32) as u32;
        let y0 = (cy - (crop_h as i32 / 2)).clamp(0, max_y as i32) as u32;
        (x0, y0)
    } else {
        (max_x / 2, max_y / 2)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Rotation & Flipping
// ─────────────────────────────────────────────────────────────────────────────

fn apply_rotation(img: &Image, deg: u32) -> Image {
    let deg = deg % 360;
    if deg == 0 {
        return Image {
            width: img.width,
            height: img.height,
            pixels: img.pixels.clone(),
        };
    }

    let (dst_w, dst_h) = if deg == 90 || deg == 270 {
        (img.height, img.width)
    } else {
        (img.width, img.height)
    };

    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];

    for y in 0..img.height {
        for x in 0..img.width {
            let (dx, dy) = match deg {
                90 => (img.height - 1 - y, x),
                180 => (img.width - 1 - x, img.height - 1 - y),
                270 => (y, img.width - 1 - x),
                _ => (x, y),
            };

            let src_idx = ((y * img.width + x) * 4) as usize;
            let dst_idx = ((dy * dst_w + dx) * 4) as usize;
            out[dst_idx..dst_idx + 4].copy_from_slice(&img.pixels[src_idx..src_idx + 4]);
        }
    }

    Image {
        width: dst_w,
        height: dst_h,
        pixels: out,
    }
}

fn apply_flip(img: &Image, flip_h: bool, flip_v: bool) -> Image {
    let mut out = img.pixels.clone();
    let w = img.width as usize;
    let h = img.height as usize;

    if flip_h {
        for y in 0..h {
            for x in 0..(w / 2) {
                let left_idx = (y * w + x) * 4;
                let right_idx = (y * w + (w - 1 - x)) * 4;
                for c in 0..4 {
                    out.swap(left_idx + c, right_idx + c);
                }
            }
        }
    }

    if flip_v {
        for y in 0..(h / 2) {
            let top_row = y * w * 4;
            let bot_row = (h - 1 - y) * w * 4;
            for i in 0..(w * 4) {
                out.swap(top_row + i, bot_row + i);
            }
        }
    }

    Image {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Canvas Extension & Padding
// ─────────────────────────────────────────────────────────────────────────────

fn apply_extend(
    img: &Image,
    ext_w: u32,
    ext_h: u32,
    gravity: &GravityType,
    background: Option<Color>,
) -> Image {
    let bg = background.unwrap_or_default();
    let mut out = vec![0u8; (ext_w as usize) * (ext_h as usize) * 4];

    // Fill with background color
    for chunk in out.chunks_exact_mut(4) {
        chunk[0] = bg.r;
        chunk[1] = bg.g;
        chunk[2] = bg.b;
        chunk[3] = bg.a;
    }

    let offset_x = match gravity {
        GravityType::West | GravityType::NorthWest | GravityType::SouthWest => 0,
        GravityType::East | GravityType::NorthEast | GravityType::SouthEast => ext_w.saturating_sub(img.width),
        _ => (ext_w.saturating_sub(img.width)) / 2,
    };

    let offset_y = match gravity {
        GravityType::North | GravityType::NorthWest | GravityType::NorthEast => 0,
        GravityType::South | GravityType::SouthWest | GravityType::SouthEast => ext_h.saturating_sub(img.height),
        _ => (ext_h.saturating_sub(img.height)) / 2,
    };

    for y in 0..img.height {
        let src_start = (y * img.width * 4) as usize;
        let src_end = src_start + (img.width * 4) as usize;
        let dst_start = (((y + offset_y) * ext_w + offset_x) * 4) as usize;
        let dst_end = dst_start + (img.width * 4) as usize;

        out[dst_start..dst_end].copy_from_slice(&img.pixels[src_start..src_end]);
    }

    Image {
        width: ext_w,
        height: ext_h,
        pixels: out,
    }
}

fn apply_padding(img: &Image, pad: &Padding, background: Option<Color>) -> Image {
    let new_w = img.width + pad.left + pad.right;
    let new_h = img.height + pad.top + pad.bottom;
    let bg = background.unwrap_or_default();

    let mut out = vec![0u8; (new_w as usize) * (new_h as usize) * 4];
    for chunk in out.chunks_exact_mut(4) {
        chunk[0] = bg.r;
        chunk[1] = bg.g;
        chunk[2] = bg.b;
        chunk[3] = bg.a;
    }

    for y in 0..img.height {
        let src_start = (y * img.width * 4) as usize;
        let src_end = src_start + (img.width * 4) as usize;
        let dst_start = (((y + pad.top) * new_w + pad.left) * 4) as usize;
        let dst_end = dst_start + (img.width * 4) as usize;

        out[dst_start..dst_end].copy_from_slice(&img.pixels[src_start..src_end]);
    }

    Image {
        width: new_w,
        height: new_h,
        pixels: out,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Filters: Blur, Sharpen, Pixelate
// ─────────────────────────────────────────────────────────────────────────────

fn apply_blur(img: &Image, sigma: f32) -> Image {
    let radius = (sigma.ceil() as i32).max(1);
    let w = img.width as i32;
    let h = img.height as i32;

    // Horizontal pass
    let mut temp = vec![0u8; img.pixels.len()];
    for y in 0..h {
        for x in 0..w {
            let mut r_sum = 0u32;
            let mut g_sum = 0u32;
            let mut b_sum = 0u32;
            let mut a_sum = 0u32;
            let mut count = 0u32;

            for k in -radius..=radius {
                let nx = (x + k).clamp(0, w - 1);
                let idx = ((y * w + nx) * 4) as usize;
                r_sum += img.pixels[idx] as u32;
                g_sum += img.pixels[idx + 1] as u32;
                b_sum += img.pixels[idx + 2] as u32;
                a_sum += img.pixels[idx + 3] as u32;
                count += 1;
            }

            let out_idx = ((y * w + x) * 4) as usize;
            temp[out_idx] = (r_sum / count) as u8;
            temp[out_idx + 1] = (g_sum / count) as u8;
            temp[out_idx + 2] = (b_sum / count) as u8;
            temp[out_idx + 3] = (a_sum / count) as u8;
        }
    }

    // Vertical pass
    let mut out = vec![0u8; img.pixels.len()];
    for y in 0..h {
        for x in 0..w {
            let mut r_sum = 0u32;
            let mut g_sum = 0u32;
            let mut b_sum = 0u32;
            let mut a_sum = 0u32;
            let mut count = 0u32;

            for k in -radius..=radius {
                let ny = (y + k).clamp(0, h - 1);
                let idx = ((ny * w + x) * 4) as usize;
                r_sum += temp[idx] as u32;
                g_sum += temp[idx + 1] as u32;
                b_sum += temp[idx + 2] as u32;
                a_sum += temp[idx + 3] as u32;
                count += 1;
            }

            let out_idx = ((y * w + x) * 4) as usize;
            out[out_idx] = (r_sum / count) as u8;
            out[out_idx + 1] = (g_sum / count) as u8;
            out[out_idx + 2] = (b_sum / count) as u8;
            out[out_idx + 3] = (a_sum / count) as u8;
        }
    }

    Image {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}

fn apply_sharpen(img: &Image, amount: f32) -> Image {
    let blurred = apply_blur(img, 1.0);
    let mut out = img.pixels.clone();

    for i in 0..out.len() / 4 {
        let idx = i * 4;
        for c in 0..3 {
            let orig = img.pixels[idx + c] as f32;
            let blur = blurred.pixels[idx + c] as f32;
            let val = orig + (orig - blur) * amount;
            out[idx + c] = val.clamp(0.0, 255.0) as u8;
        }
    }

    Image {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}

fn apply_unsharp_masking(img: &Image, amount: f32) -> Image {
    let blurred = apply_blur(img, 1.5);
    let mut out = img.pixels.clone();

    for i in 0..out.len() / 4 {
        let idx = i * 4;
        for c in 0..3 {
            let orig = img.pixels[idx + c] as f32;
            let blur = blurred.pixels[idx + c] as f32;
            let val = orig + (orig - blur) * amount;
            out[idx + c] = val.clamp(0.0, 255.0) as u8;
        }
    }

    Image {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}

fn apply_pixelate(img: &Image, size: u32) -> Image {
    let size = size.max(1);
    let mut out = img.pixels.clone();
    let w = img.width;
    let h = img.height;

    for by in (0..h).step_by(size as usize) {
        for bx in (0..w).step_by(size as usize) {
            let lead_idx = ((by * w + bx) * 4) as usize;
            let r = img.pixels[lead_idx];
            let g = img.pixels[lead_idx + 1];
            let b = img.pixels[lead_idx + 2];
            let a = img.pixels[lead_idx + 3];

            for dy in 0..size {
                let y = by + dy;
                if y >= h {
                    break;
                }
                for dx in 0..size {
                    let x = bx + dx;
                    if x >= w {
                        break;
                    }
                    let idx = ((y * w + x) * 4) as usize;
                    out[idx] = r;
                    out[idx + 1] = g;
                    out[idx + 2] = b;
                    out[idx + 3] = a;
                }
            }
        }
    }

    Image {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Watermark Compositing
// ─────────────────────────────────────────────────────────────────────────────

fn apply_watermark(img: &Image, wm: &Image, opt: &WatermarkOptions) -> Image {
    let wm_w = if opt.scale > 0.0 {
        ((img.width as f32 * opt.scale).round() as u32).max(1)
    } else {
        wm.width
    };
    let wm_h = if opt.scale > 0.0 {
        ((img.height as f32 * opt.scale).round() as u32).max(1)
    } else {
        wm.height
    };

    let resized_wm = if wm_w != wm.width || wm_h != wm.height {
        transcode::resize::resize_area(wm, wm_w, wm_h)
    } else {
        Image {
            width: wm.width,
            height: wm.height,
            pixels: wm.pixels.clone(),
        }
    };

    let (base_x, base_y) = calculate_crop_offsets(img, resized_wm.width, resized_wm.height, &opt.position);
    let x0 = (base_x as i32 + opt.x_offset).clamp(0, (img.width.saturating_sub(resized_wm.width)) as i32) as u32;
    let y0 = (base_y as i32 + opt.y_offset).clamp(0, (img.height.saturating_sub(resized_wm.height)) as i32) as u32;

    let mut out = img.pixels.clone();
    let opacity = opt.opacity.clamp(0.0, 1.0);

    for wy in 0..resized_wm.height {
        let dy = y0 + wy;
        if dy >= img.height {
            break;
        }
        for wx in 0..resized_wm.width {
            let dx = x0 + wx;
            if dx >= img.width {
                break;
            }

            let wm_idx = ((wy * resized_wm.width + wx) * 4) as usize;
            let dst_idx = ((dy * img.width + dx) * 4) as usize;

            let alpha = (resized_wm.pixels[wm_idx + 3] as f32 / 255.0) * opacity;
            if alpha <= 0.0 {
                continue;
            }

            for c in 0..3 {
                let src_c = out[dst_idx + c] as f32;
                let wm_c = resized_wm.pixels[wm_idx + c] as f32;
                out[dst_idx + c] = (src_c * (1.0 - alpha) + wm_c * alpha).round() as u8;
            }
        }
    }

    Image {
        width: img.width,
        height: img.height,
        pixels: out,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Advanced Transformations: Auto-rotate, Trim, Extend AR, Color Adjustments
// ─────────────────────────────────────────────────────────────────────────────

fn apply_auto_rotate(img: Image, bytes: &[u8]) -> Image {
    if let Some(exif) = transcode::exif::extract_from_jpeg(bytes) {
        if let Some(orientation) = exif.orientation {
            return match orientation {
                2 => apply_flip(&img, true, false),
                3 => apply_rotation(&img, 180),
                4 => apply_flip(&img, false, true),
                5 => {
                    let r = apply_rotation(&img, 90);
                    apply_flip(&r, true, false)
                }
                6 => apply_rotation(&img, 90),
                7 => {
                    let r = apply_rotation(&img, 270);
                    apply_flip(&r, true, false)
                }
                8 => apply_rotation(&img, 270),
                _ => img,
            };
        }
    }
    img
}

fn apply_trim(img: &Image, trim: &TrimOptions) -> Image {
    if img.width == 0 || img.height == 0 {
        return clone_image(img);
    }

    let w = img.width as usize;
    let h = img.height as usize;

    let ref_color = match trim.color {
        Some(c) => [c.r as f32, c.g as f32, c.b as f32],
        None => {
            let p = &img.pixels[0..3];
            [p[0] as f32, p[1] as f32, p[2] as f32]
        }
    };

    let threshold_sq = trim.threshold * trim.threshold;

    let is_match = |x: usize, y: usize| -> bool {
        let idx = (y * w + x) * 4;
        let r = img.pixels[idx] as f32;
        let g = img.pixels[idx + 1] as f32;
        let b = img.pixels[idx + 2] as f32;
        let dist_sq = (r - ref_color[0]).powi(2)
            + (g - ref_color[1]).powi(2)
            + (b - ref_color[2]).powi(2);
        dist_sq <= threshold_sq
    };

    let mut top = 0;
    while top < h {
        let mut row_matches = true;
        for x in 0..w {
            if !is_match(x, top) {
                row_matches = false;
                break;
            }
        }
        if !row_matches {
            break;
        }
        top += 1;
    }

    let mut bottom = h;
    while bottom > top {
        let mut row_matches = true;
        for x in 0..w {
            if !is_match(x, bottom - 1) {
                row_matches = false;
                break;
            }
        }
        if !row_matches {
            break;
        }
        bottom -= 1;
    }

    let mut left = 0;
    while left < w {
        let mut col_matches = true;
        for y in top..bottom {
            if !is_match(left, y) {
                col_matches = false;
                break;
            }
        }
        if !col_matches {
            break;
        }
        left += 1;
    }

    let mut right = w;
    while right > left {
        let mut col_matches = true;
        for y in top..bottom {
            if !is_match(right - 1, y) {
                col_matches = false;
                break;
            }
        }
        if !col_matches {
            break;
        }
        right -= 1;
    }

    if trim.equal_hor {
        let trim_left = left;
        let trim_right = w - right;
        let max_trim = trim_left.max(trim_right);
        left = max_trim.min(w / 2);
        right = w.saturating_sub(max_trim).max(left + 1);
    }

    if trim.equal_ver {
        let trim_top = top;
        let trim_bottom = h - bottom;
        let max_trim = trim_top.max(trim_bottom);
        top = max_trim.min(h / 2);
        bottom = h.saturating_sub(max_trim).max(top + 1);
    }

    let out_w = (right - left) as u32;
    let out_h = (bottom - top) as u32;

    if out_w == 0 || out_h == 0 {
        return clone_image(img);
    }

    let mut out = vec![0u8; (out_w * out_h * 4) as usize];
    for y in 0..out_h as usize {
        let src_start = ((top + y) * w + left) * 4;
        let dst_start = (y * out_w as usize) * 4;
        let len = (out_w as usize) * 4;
        out[dst_start..dst_start + len].copy_from_slice(&img.pixels[src_start..src_start + len]);
    }

    Image {
        width: out_w,
        height: out_h,
        pixels: out,
    }
}

fn apply_extend_aspect_ratio(
    img: &Image,
    exar: &ExtendAspectRatioOptions,
    background: Option<Color>,
) -> Image {
    if !exar.enabled || exar.ratio_w <= 0.0 || exar.ratio_h <= 0.0 || img.width == 0 || img.height == 0 {
        return clone_image(img);
    }

    let target_ratio = exar.ratio_w / exar.ratio_h;
    let current_ratio = img.width as f32 / img.height as f32;

    let (target_w, target_h) = if current_ratio < target_ratio {
        let new_w = (img.height as f32 * target_ratio).round() as u32;
        (new_w.max(img.width), img.height)
    } else {
        let new_h = (img.width as f32 / target_ratio).round() as u32;
        (img.width, new_h.max(img.height))
    };

    if target_w == img.width && target_h == img.height {
        return clone_image(img);
    }

    apply_extend(img, target_w, target_h, &exar.gravity, background)
}

fn apply_color_adjustments(
    img: &Image,
    brightness: Option<i32>,
    contrast: Option<f32>,
    saturation: Option<f32>,
) -> Image {
    let br = brightness.unwrap_or(0);
    let co = contrast.unwrap_or(1.0);
    let sa = saturation.unwrap_or(1.0);

    let mut pixels = img.pixels.clone();
    for chunk in pixels.chunks_exact_mut(4) {
        let mut r = chunk[0] as f32;
        let mut g = chunk[1] as f32;
        let mut b = chunk[2] as f32;

        // 1. Brightness
        if br != 0 {
            r += br as f32;
            g += br as f32;
            b += br as f32;
        }

        // 2. Contrast
        if (co - 1.0).abs() > 0.001 {
            r = (r - 128.0) * co + 128.0;
            g = (g - 128.0) * co + 128.0;
            b = (b - 128.0) * co + 128.0;
        }

        // 3. Saturation (Rec. 709 luma)
        if (sa - 1.0).abs() > 0.001 {
            let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            r = luma + (r - luma) * sa;
            g = luma + (g - luma) * sa;
            b = luma + (b - luma) * sa;
        }

        chunk[0] = r.clamp(0.0, 255.0) as u8;
        chunk[1] = g.clamp(0.0, 255.0) as u8;
        chunk[2] = b.clamp(0.0, 255.0) as u8;
    }

    Image {
        width: img.width,
        height: img.height,
        pixels,
    }
}

fn apply_colorize(img: &Image, colorize: &ColorizeOptions) -> Image {
    let alpha = colorize.opacity.clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return clone_image(img);
    }

    let cr = colorize.color.r as f32;
    let cg = colorize.color.g as f32;
    let cb = colorize.color.b as f32;

    let mut pixels = img.pixels.clone();
    for chunk in pixels.chunks_exact_mut(4) {
        let r = chunk[0] as f32;
        let g = chunk[1] as f32;
        let b = chunk[2] as f32;

        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let tr = luma * (cr / 255.0);
        let tg = luma * (cg / 255.0);
        let tb = luma * (cb / 255.0);

        chunk[0] = (r * (1.0 - alpha) + tr * alpha).clamp(0.0, 255.0) as u8;
        chunk[1] = (g * (1.0 - alpha) + tg * alpha).clamp(0.0, 255.0) as u8;
        chunk[2] = (b * (1.0 - alpha) + tb * alpha).clamp(0.0, 255.0) as u8;
    }

    Image {
        width: img.width,
        height: img.height,
        pixels,
    }
}

fn apply_duotone(img: &Image, duotone: &DuotoneOptions) -> Image {
    let alpha = duotone.opacity.clamp(0.0, 1.0);
    if alpha <= 0.0 {
        return clone_image(img);
    }

    let sr = duotone.shadow.r as f32;
    let sg = duotone.shadow.g as f32;
    let sb = duotone.shadow.b as f32;

    let hr = duotone.highlight.r as f32;
    let hg = duotone.highlight.g as f32;
    let hb = duotone.highlight.b as f32;

    let mut pixels = img.pixels.clone();
    for chunk in pixels.chunks_exact_mut(4) {
        let r = chunk[0] as f32;
        let g = chunk[1] as f32;
        let b = chunk[2] as f32;

        let t = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
        let dr = (1.0 - t) * sr + t * hr;
        let dg = (1.0 - t) * sg + t * hg;
        let db = (1.0 - t) * sb + t * hb;

        chunk[0] = (r * (1.0 - alpha) + dr * alpha).clamp(0.0, 255.0) as u8;
        chunk[1] = (g * (1.0 - alpha) + dg * alpha).clamp(0.0, 255.0) as u8;
        chunk[2] = (b * (1.0 - alpha) + db * alpha).clamp(0.0, 255.0) as u8;
    }

    Image {
        width: img.width,
        height: img.height,
        pixels,
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Alpha flattening and encoding
// ─────────────────────────────────────────────────────────────────────────────

fn flatten_background(img: &mut Image, bg: Color) {
    for chunk in img.pixels.chunks_exact_mut(4) {
        let alpha = chunk[3] as u32;
        if alpha < 255 {
            let inv_alpha = 255 - alpha;
            chunk[0] = ((chunk[0] as u32 * alpha + bg.r as u32 * inv_alpha) / 255) as u8;
            chunk[1] = ((chunk[1] as u32 * alpha + bg.g as u32 * inv_alpha) / 255) as u8;
            chunk[2] = ((chunk[2] as u32 * alpha + bg.b as u32 * inv_alpha) / 255) as u8;
            chunk[3] = 255;
        }
    }
}

fn encode_with_budget(
    img: &Image,
    format: ImageFormat,
    requested_quality: Option<u32>,
    max_bytes: Option<usize>,
) -> Result<Vec<u8>, PipelineError> {
    let mut quality = requested_quality.unwrap_or(85).clamp(1, 100);

    loop {
        let encoded = match format {
            ImageFormat::Jpeg => transcode::jpeg::encode(img.width, img.height, &img.pixels, quality)
                .map_err(PipelineError::EncodeFailed)?,
            ImageFormat::Png => {
                let has_alpha = img.pixels.chunks_exact(4).any(|c| c[3] < 255);
                transcode::png::encode(img.width, img.height, &img.pixels, has_alpha)
                    .map_err(PipelineError::EncodeFailed)?
            }
            ImageFormat::WebP => transcode::webp::encode(img.width, img.height, &img.pixels)
                .map_err(PipelineError::EncodeFailed)?,
            other => return Err(PipelineError::UnsupportedFormat(other)),
        };

        if let Some(max) = max_bytes {
            if encoded.len() > max && format == ImageFormat::Jpeg && quality > 20 {
                quality = quality.saturating_sub(15);
                continue;
            }
            if encoded.len() > max {
                return Err(PipelineError::MaxBytesExceeded(encoded.len()));
            }
        }

        return Ok(encoded);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_image(w: u32, h: u32, color: [u8; 4]) -> Image {
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            pixels.extend_from_slice(&color);
        }
        Image {
            width: w,
            height: h,
            pixels,
        }
    }

    #[test]
    fn test_rotation_90() {
        let img = create_test_image(10, 20, [255, 0, 0, 255]);
        let rotated = apply_rotation(&img, 90);
        assert_eq!(rotated.width, 20);
        assert_eq!(rotated.height, 10);
        assert_eq!(rotated.pixels.len(), 20 * 10 * 4);
    }

    #[test]
    fn test_blur_filter() {
        let img = create_test_image(8, 8, [128, 128, 128, 255]);
        let blurred = apply_blur(&img, 1.5);
        assert_eq!(blurred.width, 8);
        assert_eq!(blurred.height, 8);
    }

    #[test]
    fn test_pixelate_filter() {
        let img = create_test_image(16, 16, [100, 150, 200, 255]);
        let pix = apply_pixelate(&img, 4);
        assert_eq!(pix.width, 16);
        assert_eq!(pix.height, 16);
    }

    #[test]
    fn test_auto_trim() {
        // Create 20x20 white image with 10x10 red square in the center (x: 5..15, y: 5..15)
        let mut pixels = vec![255u8; 20 * 20 * 4];
        for y in 5..15 {
            for x in 5..15 {
                let idx = (y * 20 + x) * 4;
                pixels[idx] = 255;
                pixels[idx + 1] = 0;
                pixels[idx + 2] = 0;
                pixels[idx + 3] = 255;
            }
        }
        let img = Image {
            width: 20,
            height: 20,
            pixels,
        };
        let trim = TrimOptions {
            threshold: 10.0,
            color: Some(Color { r: 255, g: 255, b: 255, a: 255 }),
            equal_hor: false,
            equal_ver: false,
        };
        let trimmed = apply_trim(&img, &trim);
        assert_eq!(trimmed.width, 10);
        assert_eq!(trimmed.height, 10);
        assert_eq!(trimmed.pixels[0], 255);
        assert_eq!(trimmed.pixels[1], 0);
        assert_eq!(trimmed.pixels[2], 0);
    }

    #[test]
    fn test_extend_aspect_ratio() {
        let img = create_test_image(100, 100, [200, 100, 50, 255]);
        let exar = ExtendAspectRatioOptions {
            enabled: true,
            ratio_w: 16.0,
            ratio_h: 9.0,
            gravity: GravityType::Center,
        };
        let extended = apply_extend_aspect_ratio(&img, &exar, None);
        // Current ratio 1:1 < 16:9 (1.777), so width should extend to 178
        assert_eq!(extended.width, 178);
        assert_eq!(extended.height, 100);
    }

    #[test]
    fn test_color_adjustments() {
        let img = create_test_image(4, 4, [100, 100, 100, 255]);
        let adj = apply_color_adjustments(&img, Some(50), Some(1.2), Some(0.0));
        assert_eq!(adj.width, 4);
        assert_eq!(adj.height, 4);
        // Brightness was added, saturation 0 turned into grayscale
        assert_eq!(adj.pixels[0], adj.pixels[1]);
        assert_eq!(adj.pixels[1], adj.pixels[2]);
        assert!(adj.pixels[0] > 100);
    }

    #[test]
    fn test_colorize_and_duotone() {
        let img = create_test_image(4, 4, [128, 128, 128, 255]);
        let cl = ColorizeOptions {
            color: Color { r: 255, g: 0, b: 0, a: 255 },
            opacity: 1.0,
        };
        let colorized = apply_colorize(&img, &cl);
        assert!(colorized.pixels[0] > colorized.pixels[1]);
        assert_eq!(colorized.pixels[1], 0);

        let dt = DuotoneOptions {
            shadow: Color { r: 0, g: 0, b: 50, a: 255 },
            highlight: Color { r: 200, g: 200, b: 0, a: 255 },
            opacity: 1.0,
        };
        let duotoned = apply_duotone(&img, &dt);
        assert_eq!(duotoned.width, 4);
        assert_eq!(duotoned.height, 4);
    }

    #[test]
    fn test_resizing_nearest() {
        let img = create_test_image(10, 10, [255, 0, 0, 255]);
        let resized = apply_resize(
            &img,
            ResizeType::Fit,
            ResizingAlgorithm::Nearest,
            5,
            5,
            0,
            0,
            false,
            &GravityType::Center,
        );
        assert_eq!(resized.width, 5);
        assert_eq!(resized.height, 5);
        assert_eq!(&resized.pixels[0..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn test_unsharp_masking() {
        let img = create_test_image(8, 8, [128, 128, 128, 255]);
        let unsharp = apply_unsharp_masking(&img, 1.5);
        assert_eq!(unsharp.width, 8);
        assert_eq!(unsharp.height, 8);
    }

    #[test]
    fn test_text_watermark_generation() {
        let wm = render_text_watermark("TASMANIAN", 2);
        assert!(wm.width > 0);
        assert_eq!(wm.height, 14); // 7 * 2
        assert_eq!(wm.pixels.len(), (wm.width * wm.height * 4) as usize);
    }
}
