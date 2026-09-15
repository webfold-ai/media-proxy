//! Complete ImgProxy URL DSL options parser and model.
//!
//! Supports both basic `/signature/rt/w/h/g/el/url.ext` and advanced
//! `/signature/opt1:args/opt2:args/.../url` schemas, with Base64URL and
//! plain URL decoding, format resolution, and canonical serialization.

use base64::Engine;
use std::str::FromStr;
use thiserror::Error;

use crate::apeiron::ImageFormat;

#[derive(Debug, Error)]
pub enum OptionsError {
    #[error("Invalid request path: {0}")]
    InvalidPath(String),
    #[error("Empty image URL")]
    EmptyImageUrl,
    #[error("Invalid base64 URL encoding: {0}")]
    InvalidBase64Url(String),
    #[error("Invalid argument for option '{option}': '{arg}' (expected {expected})")]
    InvalidArgument {
        option: &'static str,
        arg: String,
        expected: &'static str,
    },
    #[error("Multiple format extensions specified in URL")]
    MultipleFormatsSpecified,
}

/// Resizing type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResizeType {
    #[default]
    Fit,
    Fill,
    FillDown,
    Force,
    Auto,
}

impl FromStr for ResizeType {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "fit" => Ok(Self::Fit),
            "fill" => Ok(Self::Fill),
            "fill-down" | "fill_down" | "fd" => Ok(Self::FillDown),
            "force" => Ok(Self::Force),
            "auto" => Ok(Self::Auto),
            _ => Err(()),
        }
    }
}

/// Resizing algorithm (interpolation kernel).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResizingAlgorithm {
    #[default]
    Bilinear,
    Nearest,
    Lanczos3,
    Cubic,
}

impl FromStr for ResizingAlgorithm {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "nearest" => Ok(Self::Nearest),
            "linear" | "bilinear" => Ok(Self::Bilinear),
            "lanczos3" | "lanczos" => Ok(Self::Lanczos3),
            "cubic" | "bicubic" => Ok(Self::Cubic),
            _ => Err(()),
        }
    }
}

/// Gravity modes for cropping and positioning.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum GravityType {
    #[default]
    Center,
    North,
    South,
    East,
    West,
    NorthEast,
    NorthWest,
    SouthEast,
    SouthWest,
    Smart,
    FocalPoint { x: f32, y: f32 },
}

impl FromStr for GravityType {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "ce" | "center" => Ok(Self::Center),
            "no" | "north" => Ok(Self::North),
            "so" | "south" => Ok(Self::South),
            "ea" | "east" => Ok(Self::East),
            "we" | "west" => Ok(Self::West),
            "noea" | "north_east" | "northeast" => Ok(Self::NorthEast),
            "nowe" | "north_west" | "northwest" => Ok(Self::NorthWest),
            "soea" | "south_east" | "southeast" => Ok(Self::SouthEast),
            "sowe" | "south_west" | "southwest" => Ok(Self::SouthWest),
            "sm" | "smart" => Ok(Self::Smart),
            _ => Err(()),
        }
    }
}

/// Padding specification (top, right, bottom, left).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Padding {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

/// RGBA color representation (0-255 per channel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Default for Color {
    fn default() -> Self {
        Self {
            r: 0,
            g: 0,
            b: 0,
            a: 0,
        }
    }
}

impl FromStr for Color {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let clean = s.trim_start_matches('#');
        match clean.len() {
            3 => {
                // Short hex RGB: e.g. "f00" -> 255, 0, 0
                let r = u8::from_str_radix(&clean[0..1].repeat(2), 16).map_err(|_| ())?;
                let g = u8::from_str_radix(&clean[1..2].repeat(2), 16).map_err(|_| ())?;
                let b = u8::from_str_radix(&clean[2..3].repeat(2), 16).map_err(|_| ())?;
                Ok(Self { r, g, b, a: 255 })
            }
            6 => {
                let r = u8::from_str_radix(&clean[0..2], 16).map_err(|_| ())?;
                let g = u8::from_str_radix(&clean[2..4], 16).map_err(|_| ())?;
                let b = u8::from_str_radix(&clean[4..6], 16).map_err(|_| ())?;
                Ok(Self { r, g, b, a: 255 })
            }
            8 => {
                let r = u8::from_str_radix(&clean[0..2], 16).map_err(|_| ())?;
                let g = u8::from_str_radix(&clean[2..4], 16).map_err(|_| ())?;
                let b = u8::from_str_radix(&clean[4..6], 16).map_err(|_| ())?;
                let a = u8::from_str_radix(&clean[6..8], 16).map_err(|_| ())?;
                Ok(Self { r, g, b, a })
            }
            _ => Err(()),
        }
    }
}

/// Watermark parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct WatermarkOptions {
    pub opacity: f32,
    pub position: GravityType,
    pub x_offset: i32,
    pub y_offset: i32,
    pub scale: f32,
}

impl Default for WatermarkOptions {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            position: GravityType::SouthEast,
            x_offset: 0,
            y_offset: 0,
            scale: 0.0,
        }
    }
}

/// Crop specification.
#[derive(Debug, Clone, PartialEq)]
pub struct CropOptions {
    pub width: u32,
    pub height: u32,
    pub gravity: GravityType,
}

/// Auto-trim parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct TrimOptions {
    pub threshold: f32,
    pub color: Option<Color>,
    pub equal_hor: bool,
    pub equal_ver: bool,
}

impl Default for TrimOptions {
    fn default() -> Self {
        Self {
            threshold: 0.0,
            color: None,
            equal_hor: false,
            equal_ver: false,
        }
    }
}

/// Extend aspect ratio parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct ExtendAspectRatioOptions {
    pub enabled: bool,
    pub ratio_w: f32,
    pub ratio_h: f32,
    pub gravity: GravityType,
}

impl Default for ExtendAspectRatioOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            ratio_w: 1.0,
            ratio_h: 1.0,
            gravity: GravityType::Center,
        }
    }
}

/// Colorize overlay parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct ColorizeOptions {
    pub color: Color,
    pub opacity: f32,
}

/// Duotone filter parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct DuotoneOptions {
    pub shadow: Color,
    pub highlight: Color,
    pub opacity: f32,
}

/// Parsed processing options.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ProcessingOptions {
    pub resize_type: ResizeType,
    pub width: u32,
    pub height: u32,
    pub min_width: u32,
    pub min_height: u32,
    pub enlarge: bool,
    pub extend: bool,
    pub extend_gravity: GravityType,
    pub extend_aspect_ratio: Option<ExtendAspectRatioOptions>,
    pub dpr: f32,
    pub zoom: (f32, f32),
    pub gravity: GravityType,
    pub crop: Option<CropOptions>,
    pub trim: Option<TrimOptions>,
    pub padding: Option<Padding>,
    pub auto_rotate: bool,
    pub rotate: u32, // 0, 90, 180, 270
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub background: Option<Color>,
    pub blur: f32,
    pub sharpen: f32,
    pub pixelate: u32,
    pub brightness: Option<i32>,
    pub contrast: Option<f32>,
    pub saturation: Option<f32>,
    pub colorize: Option<ColorizeOptions>,
    pub duotone: Option<DuotoneOptions>,
    pub watermark: Option<WatermarkOptions>,
    pub watermark_text: Option<String>,
    pub watermark_url: Option<String>,
    pub quality: Option<u32>,
    pub max_bytes: Option<usize>,
    pub target_format: Option<ImageFormat>,
    pub skip_processing_formats: Vec<ImageFormat>,
    pub raw: bool,
    pub cache_buster: Option<String>,
    pub expires: Option<u64>,
    pub filename: Option<String>,
    pub fallback_image_url: Option<String>,
    pub resizing_algorithm: ResizingAlgorithm,
    pub video_thumbnail_second: Option<f32>,
    pub unsharp_masking: Option<f32>,
}

/// Full parsed request containing signature, processing options, and source image URL.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedRequest {
    pub signature: String,
    pub path_to_verify: String,
    pub options: ProcessingOptions,
    pub source_url: String,
    pub requested_extension: Option<String>,
    pub is_encrypted: bool,
}

impl ProcessingOptions {
    pub fn new() -> Self {
        Self {
            dpr: 1.0,
            zoom: (1.0, 1.0),
            auto_rotate: true,
            ..Default::default()
        }
    }

    /// Canonical string representation for deterministic Lorelake cache keys.
    pub fn canonical_dsl(&self) -> String {
        format!(
            "rt:{:?}|w:{}|h:{}|mw:{}|mh:{}|el:{}|ex:{}:{:?}|exar:{:?}|dpr:{:.2}|z:{:.2}:{:.2}|g:{:?}|c:{:?}|trim:{:?}|pd:{:?}|ar:{}|rot:{}|fl:{}:{}|bg:{:?}|bl:{:.2}|sh:{:.2}|pix:{}|br:{:?}|co:{:?}|sa:{:?}|cl:{:?}|dt:{:?}|wm:{:?}|wmt:{:?}|wmu:{:?}|q:{:?}|mb:{:?}|fmt:{:?}|raw:{}|ra:{:?}|vts:{:?}|ush:{:?}",
            self.resize_type,
            self.width,
            self.height,
            self.min_width,
            self.min_height,
            self.enlarge,
            self.extend,
            self.extend_gravity,
            self.extend_aspect_ratio,
            self.dpr,
            self.zoom.0,
            self.zoom.1,
            self.gravity,
            self.crop,
            self.trim,
            self.padding,
            self.auto_rotate,
            self.rotate,
            self.flip_horizontal,
            self.flip_vertical,
            self.background,
            self.blur,
            self.sharpen,
            self.pixelate,
            self.brightness,
            self.contrast,
            self.saturation,
            self.colorize,
            self.duotone,
            self.watermark,
            self.watermark_text,
            self.watermark_url,
            self.quality,
            self.max_bytes,
            self.target_format,
            self.raw,
            self.resizing_algorithm,
            self.video_thumbnail_second,
            self.unsharp_masking,
        )
    }
}

/// Parse an incoming HTTP request URI into a ParsedRequest.
pub fn parse_path(request_uri: &str) -> Result<ParsedRequest, OptionsError> {
    // Strip query parameters
    let path = match request_uri.find('?') {
        Some(idx) => &request_uri[..idx],
        None => request_uri,
    };

    let trimmed = path.trim_start_matches('/');
    let mut parts: Vec<&str> = trimmed.split('/').collect();
    if parts.is_empty() || parts[0].is_empty() {
        return Err(OptionsError::InvalidPath("Path is empty".to_string()));
    }

    let signature = parts.remove(0).to_string();
    let path_to_verify = trimmed[signature.len()..].trim_start_matches('/').to_string();

    if parts.is_empty() {
        return Err(OptionsError::InvalidPath("Missing processing options and URL".to_string()));
    }

    // Check if this is the basic URL format:
    // basic format: {rt}/{w}/{h}/{g}/{el}/{url}
    if is_basic_format(&parts) {
        return parse_basic_format(&signature, &path_to_verify, &parts);
    }

    // Otherwise, parse advanced URL format
    parse_advanced_format(&signature, &path_to_verify, parts)
}

fn is_basic_format(parts: &[&str]) -> bool {
    // parts[0] = resizing_type, parts[1] = width, parts[2] = height, parts[3] = gravity, parts[4] = enlarge
    parts.len() >= 6
        && parts[0].parse::<ResizeType>().is_ok()
        && parts[1].parse::<u32>().is_ok()
        && parts[2].parse::<u32>().is_ok()
        && (parts[4] == "0" || parts[4] == "1" || parts[4].eq_ignore_ascii_case("t") || parts[4].eq_ignore_ascii_case("f"))
        && (parts.len() == 6 || parts[5] == "plain")
}

fn parse_basic_format(signature: &str, path_to_verify: &str, parts: &[&str]) -> Result<ParsedRequest, OptionsError> {
    let mut options = ProcessingOptions::new();
    options.resize_type = parts[0].parse().unwrap_or(ResizeType::Fit);
    options.width = parts[1].parse().unwrap_or(0);
    options.height = parts[2].parse().unwrap_or(0);
    options.gravity = parts[3].parse().unwrap_or(GravityType::Center);
    options.enlarge = parts[4] == "1" || parts[4].eq_ignore_ascii_case("t") || parts[4].eq_ignore_ascii_case("true");

    let url_parts = &parts[5..];
    let (source_url, requested_ext) = decode_url_segment(url_parts)?;
    if let Some(ref ext) = requested_ext {
        options.target_format = Some(ImageFormat::from_ext(ext));
    }

    let is_encrypted = source_url.starts_with("enc:");
    Ok(ParsedRequest {
        signature: signature.to_string(),
        path_to_verify: path_to_verify.to_string(),
        options,
        source_url,
        requested_extension: requested_ext,
        is_encrypted,
    })
}

fn parse_advanced_format(
    signature: &str,
    path_to_verify: &str,
    parts: Vec<&str>,
) -> Result<ParsedRequest, OptionsError> {
    let mut options = ProcessingOptions::new();

    // Find where the URL starts.
    // If a segment is "plain", all following segments are the plain URL.
    // Otherwise, the final segment(s) not containing a known option tag represent the URL.
    let mut url_start_idx = None;
    for (idx, &part) in parts.iter().enumerate() {
        if part == "plain" {
            url_start_idx = Some(idx);
            break;
        }
    }

    let (option_parts, url_parts) = match url_start_idx {
        Some(idx) => (&parts[..idx], &parts[idx..]),
        None => {
            // Find last segment that is not an option
            let last_idx = parts.len().saturating_sub(1);
            (&parts[..last_idx], &parts[last_idx..])
        }
    };

    // Parse options
    for &opt in option_parts {
        if opt.is_empty() {
            continue;
        }
        let (name, args_str) = match opt.split_once(':') {
            Some((n, a)) => (n, a),
            None => (opt, ""),
        };
        let args: Vec<&str> = if args_str.is_empty() {
            Vec::new()
        } else {
            args_str.split(':').collect()
        };

        apply_option(&mut options, name, &args)?;
    }

    // Decode URL
    let (source_url, requested_ext) = decode_url_segment(url_parts)?;
    if let Some(ref ext) = requested_ext {
        options.target_format = Some(ImageFormat::from_ext(ext));
    }

    let is_encrypted = source_url.starts_with("enc:");
    Ok(ParsedRequest {
        signature: signature.to_string(),
        path_to_verify: path_to_verify.to_string(),
        options,
        source_url,
        requested_extension: requested_ext,
        is_encrypted,
    })
}

fn apply_option(options: &mut ProcessingOptions, name: &str, args: &[&str]) -> Result<(), OptionsError> {
    match name {
        "resize" | "rs" => {
            if !args.is_empty() && !args[0].is_empty() {
                options.resize_type = args[0].parse().unwrap_or(ResizeType::Fit);
            }
            if args.len() > 1 && !args[1].is_empty() {
                options.width = args[1].parse().unwrap_or(0);
            }
            if args.len() > 2 && !args[2].is_empty() {
                options.height = args[2].parse().unwrap_or(0);
            }
            if args.len() > 3 && !args[3].is_empty() {
                options.enlarge = parse_bool(args[3]);
            }
            if args.len() > 4 && !args[4].is_empty() {
                options.extend = parse_bool(args[4]);
            }
        }
        "size" | "s" => {
            if !args.is_empty() && !args[0].is_empty() {
                options.width = args[0].parse().unwrap_or(0);
            }
            if args.len() > 1 && !args[1].is_empty() {
                options.height = args[1].parse().unwrap_or(0);
            }
            if args.len() > 2 && !args[2].is_empty() {
                options.enlarge = parse_bool(args[2]);
            }
            if args.len() > 3 && !args[3].is_empty() {
                options.extend = parse_bool(args[3]);
            }
        }
        "resizing_type" | "rt" => {
            if !args.is_empty() {
                options.resize_type = args[0].parse().unwrap_or(ResizeType::Fit);
            }
        }
        "width" | "w" => {
            if !args.is_empty() {
                options.width = args[0].parse().unwrap_or(0);
            }
        }
        "height" | "h" => {
            if !args.is_empty() {
                options.height = args[0].parse().unwrap_or(0);
            }
        }
        "min-width" | "mw" => {
            if !args.is_empty() {
                options.min_width = args[0].parse().unwrap_or(0);
            }
        }
        "min-height" | "mh" => {
            if !args.is_empty() {
                options.min_height = args[0].parse().unwrap_or(0);
            }
        }
        "zoom" | "z" => {
            if !args.is_empty() {
                let zx = args[0].parse().unwrap_or(1.0);
                let zy = if args.len() > 1 {
                    args[1].parse().unwrap_or(zx)
                } else {
                    zx
                };
                options.zoom = (zx, zy);
            }
        }
        "dpr" => {
            if !args.is_empty() {
                options.dpr = args[0].parse().unwrap_or(1.0);
            }
        }
        "enlarge" | "el" => {
            if !args.is_empty() {
                options.enlarge = parse_bool(args[0]);
            }
        }
        "extend" | "ex" => {
            if !args.is_empty() {
                options.extend = parse_bool(args[0]);
            }
            if args.len() > 1 {
                options.extend_gravity = args[1].parse().unwrap_or(GravityType::Center);
            }
        }
        "gravity" | "g" => {
            if !args.is_empty() {
                if args[0] == "fp" && args.len() >= 3 {
                    let x = args[1].parse().unwrap_or(0.5);
                    let y = args[2].parse().unwrap_or(0.5);
                    options.gravity = GravityType::FocalPoint { x, y };
                } else {
                    options.gravity = args[0].parse().unwrap_or(GravityType::Center);
                }
            }
        }
        "crop" | "c" => {
            if args.len() >= 2 {
                let w = args[0].parse().unwrap_or(0);
                let h = args[1].parse().unwrap_or(0);
                let g = if args.len() > 2 {
                    args[2].parse().unwrap_or(GravityType::Center)
                } else {
                    GravityType::Center
                };
                options.crop = Some(CropOptions {
                    width: w,
                    height: h,
                    gravity: g,
                });
            }
        }
        "padding" | "pd" => {
            let top = args.first().and_then(|s| s.parse().ok()).unwrap_or(0);
            let right = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(top);
            let bottom = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(top);
            let left = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(right);
            options.padding = Some(Padding {
                top,
                right,
                bottom,
                left,
            });
        }
        "rotate" | "rot" => {
            if !args.is_empty() {
                options.rotate = args[0].parse().unwrap_or(0);
            }
        }
        "flip" | "fl" => {
            if !args.is_empty() {
                options.flip_horizontal = parse_bool(args[0]);
            }
            if args.len() > 1 {
                options.flip_vertical = parse_bool(args[1]);
            }
        }
        "background" | "bg" => {
            if !args.is_empty() {
                if args.len() >= 3 {
                    // bg:r:g:b
                    let r = args[0].parse().unwrap_or(0);
                    let g = args[1].parse().unwrap_or(0);
                    let b = args[2].parse().unwrap_or(0);
                    options.background = Some(Color { r, g, b, a: 255 });
                } else if let Ok(color) = args[0].parse::<Color>() {
                    options.background = Some(color);
                }
            }
        }
        "blur" | "bl" => {
            if !args.is_empty() {
                options.blur = args[0].parse().unwrap_or(0.0);
            }
        }
        "sharpen" | "sh" => {
            if !args.is_empty() {
                options.sharpen = args[0].parse().unwrap_or(0.0);
            }
        }
        "pixelate" | "pix" => {
            if !args.is_empty() {
                options.pixelate = args[0].parse().unwrap_or(0);
            }
        }
        "watermark" | "wm" => {
            let opacity = args.first().and_then(|s| s.parse().ok()).unwrap_or(1.0);
            let pos = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(GravityType::SouthEast);
            let xo = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0);
            let yo = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
            let scale = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0.0);
            options.watermark = Some(WatermarkOptions {
                opacity,
                position: pos,
                x_offset: xo,
                y_offset: yo,
                scale,
            });
        }
        "quality" | "q" => {
            if !args.is_empty() {
                options.quality = args[0].parse().ok();
            }
        }
        "max_bytes" | "mb" => {
            if !args.is_empty() {
                options.max_bytes = args[0].parse().ok();
            }
        }
        "format" | "f" | "ext" => {
            if !args.is_empty() {
                options.target_format = Some(ImageFormat::from_ext(args[0]));
            }
        }
        "raw" => {
            if !args.is_empty() {
                options.raw = parse_bool(args[0]);
            } else {
                options.raw = true;
            }
        }
        "cachebuster" | "cb" => {
            if !args.is_empty() {
                options.cache_buster = Some(args[0].to_string());
            }
        }
        "expires" | "exp" => {
            if !args.is_empty() {
                options.expires = args[0].parse().ok();
            }
        }
        "filename" | "fn" => {
            if !args.is_empty() {
                options.filename = Some(args[0].to_string());
            }
        }
        "auto_rotate" | "ar" => {
            if !args.is_empty() {
                options.auto_rotate = parse_bool(args[0]);
            }
        }
        "trim" | "t" => {
            let threshold = args.first().and_then(|s| s.parse().ok()).unwrap_or(0.0);
            let color = args.get(1).and_then(|s| if s.is_empty() { None } else { s.parse::<Color>().ok() });
            let equal_hor = args.get(2).map(|s| parse_bool(s)).unwrap_or(false);
            let equal_ver = args.get(3).map(|s| parse_bool(s)).unwrap_or(false);
            options.trim = Some(TrimOptions {
                threshold,
                color,
                equal_hor,
                equal_ver,
            });
        }
        "extend_aspect_ratio" | "extend_ar" | "exar" => {
            let enabled = args.first().map(|s| parse_bool(s)).unwrap_or(true);
            let (ratio_w, ratio_h) = if args.len() > 2 {
                (args[1].parse().unwrap_or(1.0), args[2].parse().unwrap_or(1.0))
            } else if args.len() > 1 {
                if let Some((w, h)) = args[1].split_once(':') {
                    (w.parse().unwrap_or(1.0), h.parse().unwrap_or(1.0))
                } else {
                    (args[1].parse().unwrap_or(1.0), 1.0)
                }
            } else {
                (1.0, 1.0)
            };
            let gravity = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(GravityType::Center);
            options.extend_aspect_ratio = Some(ExtendAspectRatioOptions {
                enabled,
                ratio_w,
                ratio_h,
                gravity,
            });
        }
        "brightness" | "br" => {
            if let Some(val) = args.first().and_then(|s| s.parse().ok()) {
                options.brightness = Some(val);
            }
        }
        "contrast" | "co" => {
            if let Some(val) = args.first().and_then(|s| s.parse().ok()) {
                options.contrast = Some(val);
            }
        }
        "saturation" | "sa" => {
            if let Some(val) = args.first().and_then(|s| s.parse().ok()) {
                options.saturation = Some(val);
            }
        }
        "colorize" | "cl" => {
            let opacity = args.first().and_then(|s| s.parse().ok()).unwrap_or(1.0);
            let color = args.get(1).and_then(|s| s.parse::<Color>().ok()).unwrap_or_default();
            options.colorize = Some(ColorizeOptions { color, opacity });
        }
        "duotone" | "dt" => {
            let opacity = args.first().and_then(|s| s.parse().ok()).unwrap_or(1.0);
            let shadow = args.get(1).and_then(|s| s.parse::<Color>().ok()).unwrap_or(Color { r: 0, g: 0, b: 0, a: 255 });
            let highlight = args.get(2).and_then(|s| s.parse::<Color>().ok()).unwrap_or(Color { r: 255, g: 255, b: 255, a: 255 });
            options.duotone = Some(DuotoneOptions { shadow, highlight, opacity });
        }
        "fallback_image_url" | "fbi" => {
            if let Some(url_seg) = args.first() {
                options.fallback_image_url = Some(url_seg.to_string());
            }
        }
        "video_thumbnail_second" | "vts" => {
            if let Some(val) = args.first().and_then(|s| s.parse().ok()) {
                options.video_thumbnail_second = Some(val);
            }
        }
        "resizing_algorithm" | "ra" => {
            if let Some(val) = args.first().and_then(|s| s.parse().ok()) {
                options.resizing_algorithm = val;
            }
        }
        "watermark_text" | "wmt" => {
            if let Some(text) = args.first() {
                options.watermark_text = Some(text.to_string());
            }
        }
        "watermark_url" | "wmu" => {
            if let Some(url) = args.first() {
                options.watermark_url = Some(url.to_string());
            }
        }
        "unsharp_masking" | "ush" => {
            if let Some(val) = args.first().and_then(|s| s.parse().ok()) {
                options.unsharp_masking = Some(val);
            }
        }
        "preset" | "pr" => {
            for &preset_name in args {
                apply_named_preset(options, preset_name)?;
            }
        }
        _ => {
            // Unknown or unsupported options ignored gracefully
        }
    }
    Ok(())
}

fn apply_named_preset(options: &mut ProcessingOptions, name: &str) -> Result<(), OptionsError> {
    match name {
        "thumb" | "thumbnail" => {
            options.resize_type = ResizeType::Fill;
            options.width = 150;
            options.height = 150;
            options.gravity = GravityType::Smart;
        }
        "small" => {
            options.resize_type = ResizeType::Fit;
            options.width = 300;
            options.height = 300;
        }
        "medium" => {
            options.resize_type = ResizeType::Fit;
            options.width = 600;
            options.height = 600;
        }
        "large" => {
            options.resize_type = ResizeType::Fit;
            options.width = 1200;
            options.height = 1200;
        }
        "avatar" => {
            options.resize_type = ResizeType::Fill;
            options.width = 128;
            options.height = 128;
            options.gravity = GravityType::Smart;
            options.crop = Some(CropOptions {
                width: 128,
                height: 128,
                gravity: GravityType::Smart,
            });
        }
        _ => {
            // Check if defined in IMGPROXY_PRESETS environment variable, format: name=opt1/opt2...
            if let Ok(env_presets) = std::env::var("IMGPROXY_PRESETS") {
                for pair in env_presets.split(',') {
                    if let Some((p_name, p_opts)) = pair.split_once('=') {
                        if p_name.trim() == name {
                            for opt in p_opts.split('/') {
                                if opt.is_empty() { continue; }
                                let (n, a) = opt.split_once(':').unwrap_or((opt, ""));
                                let sub_args: Vec<&str> = if a.is_empty() { Vec::new() } else { a.split(':').collect() };
                                apply_option(options, n, &sub_args)?;
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn parse_bool(s: &str) -> bool {
    s == "1"
        || s.eq_ignore_ascii_case("t")
        || s.eq_ignore_ascii_case("true")
        || s.eq_ignore_ascii_case("yes")
        || s.eq_ignore_ascii_case("on")
}

fn decode_url_segment(parts: &[&str]) -> Result<(String, Option<String>), OptionsError> {
    if parts.is_empty() {
        return Err(OptionsError::EmptyImageUrl);
    }

    // Check if encrypted URL format: `enc/...` or `encrypted/...`
    if parts[0] == "enc" || parts[0] == "encrypted" {
        let enc_parts = &parts[1..];
        if enc_parts.is_empty() {
            return Err(OptionsError::EmptyImageUrl);
        }
        let combined = enc_parts.join("");
        let (ct, format) = match combined.rsplit_once('.') {
            Some((b, f)) if !b.is_empty() => (b, Some(f.to_string())),
            _ => (combined.as_str(), None),
        };
        return Ok((format!("enc:{}", ct), format));
    }

    // Check if plain URL format: `plain/http://...`
    if parts[0] == "plain" {
        let plain_parts = &parts[1..];
        if plain_parts.is_empty() {
            return Err(OptionsError::EmptyImageUrl);
        }

        let combined = plain_parts.join("/");
        // Format extension can be appended as `@ext`
        let (raw_url, format) = match combined.rsplit_once('@') {
            Some((u, f)) if !f.contains('/') => (u, Some(f.to_string())),
            _ => (combined.as_str(), None),
        };

        // Re-denormalize URL slashes: e.g. "https:/example.com" -> "https://example.com"
        let unescaped = redenormalize_url(raw_url);
        return Ok((unescaped, format));
    }

    // Otherwise, Base64URL-encoded
    let combined = parts.join("");
    // Extension can be appended as `.ext`
    let (b64_part, format) = match combined.rsplit_once('.') {
        Some((b, f)) if !b.is_empty() => (b, Some(f.to_string())),
        _ => (combined.as_str(), None),
    };

    let cleaned = b64_part.trim_end_matches('=');
    let decoded_bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(cleaned)
        .map_err(|e| OptionsError::InvalidBase64Url(e.to_string()))?;

    let decoded_url = String::from_utf8(decoded_bytes)
        .map_err(|e| OptionsError::InvalidBase64Url(e.to_string()))?;

    Ok((decoded_url, format))
}

fn redenormalize_url(u: &str) -> String {
    // If URL begins with "scheme:/something" (single slash from reverse proxy normalization), fix it to "scheme://something"
    if let Some(idx) = u.find(":/") {
        if idx + 2 < u.len() && &u[idx..idx + 3] != "://" {
            let scheme = &u[..idx];
            let rest = &u[idx + 2..];
            return format!("{}://{}", scheme, rest);
        }
    }
    u.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_basic_format() {
        let path = "/unsafe/fill/300/400/ce/1/plain/https://example.com/image.png@webp";
        let req = parse_path(path).unwrap();
        assert_eq!(req.signature, "unsafe");
        assert_eq!(req.options.resize_type, ResizeType::Fill);
        assert_eq!(req.options.width, 300);
        assert_eq!(req.options.height, 400);
        assert_eq!(req.options.gravity, GravityType::Center);
        assert!(req.options.enlarge);
        assert_eq!(req.source_url, "https://example.com/image.png");
        assert_eq!(req.options.target_format, Some(ImageFormat::WebP));
    }

    #[test]
    fn test_parse_advanced_format() {
        let path = "/unsafe/rs:fit:800:600:1/g:sm/bl:2.5/q:90/f:jpg/plain/http://mycdn.com/asset.jpg";
        let req = parse_path(path).unwrap();
        assert_eq!(req.signature, "unsafe");
        assert_eq!(req.options.resize_type, ResizeType::Fit);
        assert_eq!(req.options.width, 800);
        assert_eq!(req.options.height, 600);
        assert!(req.options.enlarge);
        assert_eq!(req.options.gravity, GravityType::Smart);
        assert_eq!(req.options.blur, 2.5);
        assert_eq!(req.options.quality, Some(90));
        assert_eq!(req.options.target_format, Some(ImageFormat::Jpeg));
        assert_eq!(req.source_url, "http://mycdn.com/asset.jpg");
    }

    #[test]
    fn test_parse_base64_url() {
        // "http://example.com/flower.png" in URL-safe base64 is "aHR0cDovL2V4YW1wbGUuY29tL2Zsb3dlci5wbmc"
        let path = "/mysig/w:500/h:500/aHR0cDovL2V4YW1wbGUuY29tL2Zsb3dlci5wbmc.webp";
        let req = parse_path(path).unwrap();
        assert_eq!(req.signature, "mysig");
        assert_eq!(req.options.width, 500);
        assert_eq!(req.options.height, 500);
        assert_eq!(req.source_url, "http://example.com/flower.png");
        assert_eq!(req.options.target_format, Some(ImageFormat::WebP));
    }

    #[test]
    fn test_parse_advanced_features() {
        let path = "/unsafe/t:10:ffffff:1:1/exar:1:16:9:ce/br:15/co:1.2/sa:0.8/cl:0.5:ff0000/dt:0.7:000033:ffcc00/ar:0/fbi:fallback.png/plain/http://example.com/image.png";
        let req = parse_path(path).unwrap();
        assert!(!req.options.auto_rotate);
        let trim = req.options.trim.unwrap();
        assert_eq!(trim.threshold, 10.0);
        assert_eq!(trim.color, Some(Color { r: 255, g: 255, b: 255, a: 255 }));
        assert!(trim.equal_hor);
        assert!(trim.equal_ver);

        let exar = req.options.extend_aspect_ratio.unwrap();
        assert!(exar.enabled);
        assert_eq!(exar.ratio_w, 16.0);
        assert_eq!(exar.ratio_h, 9.0);
        assert_eq!(exar.gravity, GravityType::Center);

        assert_eq!(req.options.brightness, Some(15));
        assert_eq!(req.options.contrast, Some(1.2));
        assert_eq!(req.options.saturation, Some(0.8));

        let cl = req.options.colorize.unwrap();
        assert_eq!(cl.opacity, 0.5);
        assert_eq!(cl.color, Color { r: 255, g: 0, b: 0, a: 255 });

        let dt = req.options.duotone.unwrap();
        assert_eq!(dt.opacity, 0.7);
        assert_eq!(dt.shadow, Color { r: 0, g: 0, b: 51, a: 255 });
        assert_eq!(dt.highlight, Color { r: 255, g: 204, b: 0, a: 255 });

        assert_eq!(req.options.fallback_image_url, Some("fallback.png".to_string()));
    }

    #[test]
    fn test_parse_presets() {
        let path = "/unsafe/pr:thumbnail/plain/http://example.com/photo.jpg";
        let req = parse_path(path).unwrap();
        assert_eq!(req.options.width, 150);
        assert_eq!(req.options.height, 150);
        assert_eq!(req.options.resize_type, ResizeType::Fill);
        assert_eq!(req.options.gravity, GravityType::Smart);
    }
}
