//! Deterministic in-memory rasterization via `usvg` + `resvg` + `tiny-skia` and PNG/WebP encoding.

use std::io::Cursor;

use image::{ImageFormat, RgbaImage};
use qr_core::spec::OutputFormat;
use resvg::tiny_skia;
use resvg::usvg::{self, ImageHrefResolver, Options, Resolvers};

use crate::error::RenderError;
use crate::fonts::FontRegistry;
use crate::sanitizer::{encode_rgba_png, unpremultiply_pixmap};
use crate::scene::VectorScene;

/// Unverified rendered artifacts produced by `qr-render`.
///
/// Must pass through `qr-verify::verify_and_seal` before being written to disk.
#[derive(Debug, Clone)]
pub struct RenderedArtifacts {
    /// Static SVG subset (used for rasterization and verification).
    pub static_svg: String,
    /// Interactive SVG 2 document (may include `<a href>`).
    pub interactive_svg: String,
    /// Native-resolution rasterized RGBA image for optical verification.
    pub rgba_image: RgbaImage,
    /// Optional encoded PNG bytes (populated if `OutputFormat::Png` requested).
    pub png_bytes: Option<Vec<u8>>,
    /// Optional encoded WebP bytes (populated if `OutputFormat::Webp` requested).
    pub webp_bytes: Option<Vec<u8>>,
}

/// Rasterizes a static SVG string into an `RgbaImage` of target width `target_width_px`
/// (preserving aspect ratio) using the shared deterministic `FontRegistry`.
pub fn rasterize_svg_str(
    static_svg: &str,
    target_width_px: u32,
    fonts: &FontRegistry,
) -> Result<RgbaImage, RenderError> {
    let opt = Options {
        resources_dir: None,
        font_family: fonts.default_family().to_owned(),
        ..Options::default()
    };
    let font_resolver = fonts.make_resolver();
    let resolvers = Resolvers {
        image_href: ImageHrefResolver {
            resolve_data: ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _, _| None),
        },
        font: &font_resolver,
    };

    let tree = usvg::Tree::from_str(static_svg, &opt, &resolvers).map_err(|err| {
        RenderError::SvgParse {
            reason: err.to_string(),
        }
    })?;

    let size = tree.size();
    let src_w = size.width();
    let src_h = size.height();
    if src_w <= 0.0 || src_h <= 0.0 {
        return Err(RenderError::Raster {
            reason: "SVG scene has zero dimensions".to_owned(),
        });
    }

    let scale = target_width_px as f32 / src_w;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "target_height is positive and bounded by 4096 * aspect_ratio"
    )]
    let target_height_px = (src_h * scale).round().max(1.0) as u32;

    let mut pixmap =
        tiny_skia::Pixmap::new(target_width_px, target_height_px).ok_or_else(|| {
            RenderError::Raster {
                reason: format!("failed to allocate pixmap {target_width_px}x{target_height_px}"),
            }
        })?;

    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let raw = unpremultiply_pixmap(&pixmap);
    RgbaImage::from_raw(target_width_px, target_height_px, raw).ok_or_else(|| RenderError::Raster {
        reason: "failed to construct RgbaImage from rendered pixmap".to_owned(),
    })
}

/// Renders a `VectorScene` to static/interactive SVG, native RGBA pixmap, and requested raster formats.
#[tracing::instrument(skip(scene, fonts, formats))]
pub fn render_artifacts(
    scene: &VectorScene,
    raster_size_px: u32,
    formats: &[OutputFormat],
    fonts: &FontRegistry,
) -> Result<RenderedArtifacts, RenderError> {
    let static_svg = scene.to_static_svg();
    let interactive_svg = scene.to_interactive_svg();
    let rgba_image = rasterize_svg_str(&static_svg, raster_size_px, fonts)?;

    let png_bytes = if formats.contains(&OutputFormat::Png) {
        Some(encode_rgba_png(&rgba_image)?)
    } else {
        None
    };

    let webp_bytes = if formats.contains(&OutputFormat::Webp) {
        Some(encode_rgba_webp(&rgba_image)?)
    } else {
        None
    };

    Ok(RenderedArtifacts {
        static_svg,
        interactive_svg,
        rgba_image,
        png_bytes,
        webp_bytes,
    })
}

fn encode_rgba_webp(img: &RgbaImage) -> Result<Vec<u8>, RenderError> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::WebP)
        .map_err(|err| RenderError::Raster {
            reason: format!("WebP encoding failed: {err}"),
        })?;
    Ok(buf.into_inner())
}
