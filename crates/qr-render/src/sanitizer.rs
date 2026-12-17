//! Asset sanitization firewall and bounded concurrent cache for SVG and raster logos (ADR-009).

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use image::imageops::FilterType;
use image::{ImageFormat, ImageReader, Limits, Rgba, RgbaImage};
use qr_core::color::RgbColor;
use qr_core::spec::LogoContainerShape;
use quick_cache::sync::Cache;
use resvg::tiny_skia;
use resvg::usvg::{self, ImageHrefResolver, Options, Resolvers};
use sha2::{Digest as _, Sha256};

use crate::error::RenderError;

/// Maximum allowed logo file size on disk (5 MiB).
pub const MAX_LOGO_FILE_BYTES: usize = 5 * 1024 * 1024;
/// Maximum allowed raster logo width or height (4096 px).
pub const MAX_LOGO_DIMENSION_PX: u32 = 4096;
/// Maximum allowed raster decode allocation (64 MiB).
pub const MAX_LOGO_DECODE_ALLOC_BYTES: u64 = 64 * 1024 * 1024;
/// Minimum rasterization density for SVG logos (512 px).
const MIN_SANITIZED_LOGO_PX: u32 = 512;

/// Input logo asset already read safely from disk or memory.
#[derive(Debug, Clone)]
pub struct RawLogoAsset {
    /// Logical name or extension hint (e.g. `logos/acme-mark.svg`).
    pub hint_name: String,
    /// Raw file bytes.
    pub bytes: Vec<u8>,
}

/// Sanitized logo ready for isolated embedding as a `data:image/png;base64,...` URI.
#[derive(Debug, Clone)]
pub struct SanitizedLogo {
    /// Self-contained PNG Data URI.
    pub data_uri: String,
    /// Rendered pixel width.
    pub width: u32,
    /// Rendered pixel height.
    pub height: u32,
}

/// Thread-safe logo sanitizer with bounded LRU/S3-FIFO cache (32 entries).
pub struct AssetSanitizer {
    cache: Cache<String, SanitizedLogo>,
}

impl std::fmt::Debug for AssetSanitizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssetSanitizer")
            .field("cached_entries", &self.cache.len())
            .finish()
    }
}

impl Default for AssetSanitizer {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetSanitizer {
    /// Creates a new sanitizer with a 32-entry concurrent cache.
    pub fn new() -> Self {
        Self {
            cache: Cache::new(32),
        }
    }

    /// Sanitizes an SVG or raster logo into an isolated high-density PNG Data URI.
    pub fn sanitize(
        &self,
        asset: &RawLogoAsset,
        target_px: u32,
        shape: LogoContainerShape,
        container_bg: RgbColor,
    ) -> Result<SanitizedLogo, RenderError> {
        if asset.bytes.is_empty() {
            return Err(RenderError::AssetUnsafe {
                reason: "logo file is empty".to_owned(),
            });
        }
        if asset.bytes.len() > MAX_LOGO_FILE_BYTES {
            return Err(RenderError::AssetUnsafe {
                reason: format!(
                    "logo file exceeds maximum size of {} bytes (got {} bytes)",
                    MAX_LOGO_FILE_BYTES,
                    asset.bytes.len()
                ),
            });
        }

        let render_px = target_px.clamp(MIN_SANITIZED_LOGO_PX, 1024);
        let cache_key = compute_cache_key(&asset.bytes, render_px, shape, container_bg);
        if let Some(hit) = self.cache.get(&cache_key) {
            return Ok(hit);
        }

        let is_svg = is_svg_asset(&asset.hint_name, &asset.bytes);
        let rgba = if is_svg {
            sanitize_svg_to_rgba(&asset.bytes, render_px)?
        } else {
            sanitize_raster_to_rgba(&asset.bytes, render_px)?
        };

        let masked = apply_container_and_mask(&rgba, shape, container_bg);
        let png_bytes = encode_rgba_png(&masked)?;
        let data_uri = format!("data:image/png;base64,{}", BASE64_STD.encode(&png_bytes));

        let sanitized = SanitizedLogo {
            data_uri,
            width: masked.width(),
            height: masked.height(),
        };
        self.cache.insert(cache_key, sanitized.clone());
        Ok(sanitized)
    }
}

fn compute_cache_key(
    bytes: &[u8],
    render_px: u32,
    shape: LogoContainerShape,
    bg: RgbColor,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    format!("{digest:x}:{render_px}:{shape:?}:{bg}")
}

fn is_svg_asset(hint_name: &str, bytes: &[u8]) -> bool {
    if hint_name.to_ascii_lowercase().ends_with(".svg") {
        return true;
    }
    if let Some(prefix) = bytes.get(..bytes.len().min(512))
        && let Ok(head) = std::str::from_utf8(prefix)
    {
        let trimmed = head.trim_start();
        return trimmed.starts_with("<svg") || trimmed.starts_with("<?xml");
    }
    false
}

/// Rejects hostile SVG constructs before parsing, then rasterizes in complete isolation via `usvg`.
fn sanitize_svg_to_rgba(bytes: &[u8], render_px: u32) -> Result<RgbaImage, RenderError> {
    let text = std::str::from_utf8(bytes).map_err(|err| RenderError::AssetUnsafe {
        reason: format!("SVG logo is not valid UTF-8: {err}"),
    })?;

    let lower = text
        .to_ascii_lowercase()
        .replace("http://www.w3.org/2000/svg", "")
        .replace("http://www.w3.org/1999/xlink", "");
    for forbidden in [
        "<script",
        "<foreignobject",
        "<!entity",
        "javascript:",
        "vbscript:",
        "onload=",
        "onerror=",
        "onclick=",
        "onmouseover=",
        "http://",
        "https://",
        "file://",
    ] {
        if lower.contains(forbidden) {
            return Err(RenderError::AssetUnsafe {
                reason: format!(
                    "SVG logo contains forbidden active or external construct `{forbidden}`"
                ),
            });
        }
    }

    let opt = Options {
        resources_dir: None,
        ..Options::default()
    };
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _, _| None),
        },
        ..Resolvers::default()
    };

    let tree =
        usvg::Tree::from_data(bytes, &opt, &resolvers).map_err(|err| RenderError::AssetUnsafe {
            reason: format!("usvg rejected SVG logo: {err}"),
        })?;

    let size = tree.size();
    let src_w = size.width();
    let src_h = size.height();
    if src_w <= 0.0 || src_h <= 0.0 || !src_w.is_finite() || !src_h.is_finite() {
        return Err(RenderError::AssetUnsafe {
            reason: "SVG logo has invalid zero or non-finite dimensions".to_owned(),
        });
    }

    let mut pixmap =
        tiny_skia::Pixmap::new(render_px, render_px).ok_or_else(|| RenderError::Raster {
            reason: "failed to allocate logo pixmap".to_owned(),
        })?;

    let scale = (render_px as f32 / src_w).min(render_px as f32 / src_h);
    let dx = (render_px as f32 - src_w * scale) * 0.5;
    let dy = (render_px as f32 - src_h * scale) * 0.5;
    let transform = tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy);

    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Un-premultiply tiny-skia RGBA to straight RGBA for `image::RgbaImage`.
    let raw = unpremultiply_pixmap(&pixmap);
    RgbaImage::from_raw(render_px, render_px, raw).ok_or_else(|| RenderError::Raster {
        reason: "failed to construct RgbaImage from SVG logo pixmap".to_owned(),
    })
}

fn sanitize_raster_to_rgba(bytes: &[u8], render_px: u32) -> Result<RgbaImage, RenderError> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| RenderError::AssetUnsafe {
            reason: format!("failed to probe raster image format: {err}"),
        })?;

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_LOGO_DIMENSION_PX);
    limits.max_image_height = Some(MAX_LOGO_DIMENSION_PX);
    limits.max_alloc = Some(MAX_LOGO_DECODE_ALLOC_BYTES);
    reader.limits(limits);

    let decoded = reader.decode().map_err(|err| RenderError::AssetUnsafe {
        reason: format!("raster logo rejected (invalid format or decompression bomb): {err}"),
    })?;

    let rgba = decoded.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 {
        return Err(RenderError::AssetUnsafe {
            reason: "raster logo has zero dimensions".to_owned(),
        });
    }

    // Fit centered into square `render_px x render_px` canvas preserving aspect ratio.
    let scale = (f64::from(render_px) / f64::from(w)).min(f64::from(render_px) / f64::from(h));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "scaled dimensions are positive and bounded by render_px <= 1024"
    )]
    let new_w = ((f64::from(w) * scale).round() as u32).clamp(1, render_px);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "scaled dimensions are positive and bounded by render_px <= 1024"
    )]
    let new_h = ((f64::from(h) * scale).round() as u32).clamp(1, render_px);

    let resized = image::imageops::resize(&rgba, new_w, new_h, FilterType::Lanczos3);
    let mut canvas = RgbaImage::from_pixel(render_px, render_px, Rgba([0, 0, 0, 0]));
    let ox = (render_px - new_w) / 2;
    let oy = (render_px - new_h) / 2;
    image::imageops::overlay(&mut canvas, &resized, i64::from(ox), i64::from(oy));
    Ok(canvas)
}

fn apply_container_and_mask(src: &RgbaImage, shape: LogoContainerShape, bg: RgbColor) -> RgbaImage {
    let (w, h) = src.dimensions();
    if shape == LogoContainerShape::None {
        return src.clone();
    }

    let mut out = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
    let half_w = f64::from(w) * 0.5;
    let half_h = f64::from(h) * 0.5;
    let pad_scale = 0.84;

    for y in 0..h {
        for x in 0..w {
            let nx = (f64::from(x) + 0.5 - half_w) / half_w;
            let ny = (f64::from(y) + 0.5 - half_h) / half_h;
            let inside = match shape {
                LogoContainerShape::None | LogoContainerShape::Square => true,
                LogoContainerShape::Circle => nx * nx + ny * ny <= 1.0,
                LogoContainerShape::Squircle => nx.abs().powi(4) + ny.abs().powi(4) <= 1.0,
            };
            if !inside {
                continue;
            }

            // Sample logo slightly inset inside container for crisp margin.
            let sx = ((nx / pad_scale) * half_w + half_w).floor();
            let sy = ((ny / pad_scale) * half_h + half_h).floor();
            let fg = if sx >= 0.0 && sy >= 0.0 && sx < f64::from(w) && sy < f64::from(h) {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "sx and sy are bounds-checked within 0..w and 0..h"
                )]
                let px = src.get_pixel(sx as u32, sy as u32);
                *px
            } else {
                Rgba([0, 0, 0, 0])
            };

            let alpha = f64::from(fg[3]) / 255.0;
            let blend = |f: u8, b: u8| -> u8 {
                let v = f64::from(f) * alpha + f64::from(b) * (1.0 - alpha);
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "blended sRGB channel is clamped to 0.0..=255.0"
                )]
                {
                    v.round().clamp(0.0, 255.0) as u8
                }
            };
            out.put_pixel(
                x,
                y,
                Rgba([
                    blend(fg[0], bg.r),
                    blend(fg[1], bg.g),
                    blend(fg[2], bg.b),
                    255,
                ]),
            );
        }
    }
    out
}

pub(crate) fn unpremultiply_pixmap(pixmap: &tiny_skia::Pixmap) -> Vec<u8> {
    let data = pixmap.data();
    let mut out = Vec::with_capacity(data.len());
    for &[r, g, b, a] in data.as_chunks::<4>().0 {
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            out.extend_from_slice(&[r, g, b, 255]);
        } else {
            let af = f32::from(a) / 255.0;
            let unpre = |c: u8| -> u8 {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "unpremultiplied sRGB channel is clamped to 0.0..=255.0"
                )]
                {
                    (f32::from(c) / af).round().clamp(0.0, 255.0) as u8
                }
            };
            out.extend_from_slice(&[unpre(r), unpre(g), unpre(b), a]);
        }
    }
    out
}

pub(crate) fn encode_rgba_png(img: &RgbaImage) -> Result<Vec<u8>, RenderError> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|err| RenderError::Raster {
            reason: format!("PNG encoding failed: {err}"),
        })?;
    Ok(buf.into_inner())
}
