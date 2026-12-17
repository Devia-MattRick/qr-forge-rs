//! Closed-loop dual-engine optical verification (`rqrr` + `rxing`) and `VerifiedArtifacts` typestate.
//!
//! No code outside this crate can construct [`VerifiedArtifacts`], guaranteeing at compile time
//! that every QR written to disk has passed optical decoding verification.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{GrayImage, ImageReader, Limits, RgbaImage};
use qr_core::spec::{SpecWarning, VerifyProfile};
use qr_render::fonts::FontRegistry;
use qr_render::raster::{RenderedArtifacts, rasterize_svg_str};
use qr_render::sanitizer::{
    MAX_LOGO_DECODE_ALLOC_BYTES, MAX_LOGO_DIMENSION_PX, MAX_LOGO_FILE_BYTES,
};
use rxing::common::HybridBinarizer;
use rxing::qrcode::QRCodeReader;
use rxing::{BinaryBitmap, DecodeHints, Luma8LuminanceSource, Reader as _};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Optical verification error returned when closed-loop decoding fails.
#[derive(Debug, Error)]
pub enum VerifyError {
    /// One or more required decoders failed to read the expected payload.
    #[error("optical verification failed: {reason}")]
    DecodeFailed {
        /// Detailed explanation of which engine/condition failed.
        reason: String,
        /// Whether `rxing` passed native decoding while `rqrr` failed.
        only_rqrr_failed: bool,
    },

    /// External file could not be decoded as an image or SVG.
    #[error("unable to read image for verification: {reason}")]
    InvalidInputImage {
        /// Detailed explanation.
        reason: String,
    },
}

impl VerifyError {
    /// Stable wire error code.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::DecodeFailed { .. } => "ERR_VERIFY_DECODE_FAILED",
            Self::InvalidInputImage { .. } => "ERR_ASSET_UNSAFE",
        }
    }

    /// Actionable remediation steps for AI agents.
    pub fn remediation(&self) -> Vec<String> {
        match self {
            Self::DecodeFailed {
                only_rqrr_failed: true,
                ..
            } => vec![
                "Switch `module_style` to 'rounded' or 'square', or reduce `logo_max_area_ratio` to <= 0.16.".to_owned(),
                "Alternatively, for highly stylized digital-only QR codes, set `verify_profile` to 'branded_tolerant'.".to_owned(),
            ],
            Self::DecodeFailed {
                only_rqrr_failed: false,
                ..
            } => vec![
                "Reduce styling aggressiveness (`dots` -> `rounded` or `square`), reduce logo area ratio, or increase contrast >= 7.0:1.".to_owned(),
                "Increase `raster_size_px` (e.g. 1024) or `min_qr_version`.".to_owned(),
            ],
            Self::InvalidInputImage { .. } => vec![
                "Provide a valid PNG, WebP, JPEG, or SVG file within 5 MiB and 4096x4096 px.".to_owned(),
            ],
        }
    }
}

/// Summary of closed-loop dual-engine optical verification checks.
#[expect(
    clippy::struct_excessive_bools,
    reason = "wire JSON verification metrics match the PRD/MCP output schema"
)]
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct VerificationReport {
    /// Strictness profile applied.
    pub profile: VerifyProfile,
    /// Native resolution passed required decoders.
    pub verified_native: bool,
    /// Downscaled 256px passed required decoders.
    pub verified_downscaled_256px: bool,
    /// Stress pass (0.8px Gaussian blur in `strict`, 80% contrast in `branded_tolerant`) passed.
    pub verified_stress: bool,
    /// Whether `rqrr` decoded the exact payload on all 3 passes.
    pub rqrr_passed: bool,
    /// Whether `rxing` decoded the exact payload on all 3 passes.
    pub rxing_passed: bool,
    /// Structured non-fatal warnings (e.g. `rqrr` warning in `branded_tolerant`).
    pub warnings: Vec<SpecWarning>,
}

/// Sealed typestate proof that QR artifacts passed closed-loop optical verification.
///
/// Fields are private and constructible ONLY inside [`verify_and_seal`].
#[derive(Debug)]
pub struct VerifiedArtifacts {
    static_svg: String,
    interactive_svg: String,
    png_bytes: Option<Vec<u8>>,
    webp_bytes: Option<Vec<u8>>,
    report: VerificationReport,
}

impl VerifiedArtifacts {
    /// Static SVG subset (without `<a>`).
    pub fn static_svg(&self) -> &str {
        &self.static_svg
    }

    /// Interactive SVG 2 output (may include `<a href>`).
    pub fn interactive_svg(&self) -> &str {
        &self.interactive_svg
    }

    /// Encoded PNG bytes if PNG format was requested.
    pub fn png_bytes(&self) -> Option<&[u8]> {
        self.png_bytes.as_deref()
    }

    /// Encoded WebP bytes if WebP format was requested.
    pub fn webp_bytes(&self) -> Option<&[u8]> {
        self.webp_bytes.as_deref()
    }

    /// Optical verification report.
    pub const fn report(&self) -> &VerificationReport {
        &self.report
    }
}

/// Verifies `rendered` artifacts with the dual-engine (`rqrr` + `rxing`) optical battery
/// and seals them into [`VerifiedArtifacts`] on success.
#[tracing::instrument(skip(rendered, expected_payload))]
pub fn verify_and_seal(
    rendered: RenderedArtifacts,
    expected_payload: &str,
    profile: VerifyProfile,
) -> Result<VerifiedArtifacts, VerifyError> {
    let native_luma = rgba_to_luma(&rendered.rgba_image);
    let downscaled_luma = downscale_to_width(&native_luma, 256);
    let stress_luma = match profile {
        VerifyProfile::Strict => image::imageops::blur(&native_luma, 0.8),
        VerifyProfile::BrandedTolerant => reduce_contrast(&native_luma, 0.8),
    };

    let (zxing_native, quirc_native) = decode_both(&native_luma);
    let (zxing_256, quirc_256) = decode_both(&downscaled_luma);
    let (zxing_stress, quirc_stress) = decode_both(&stress_luma);

    let zxing_native_ok = zxing_native.as_deref() == Some(expected_payload);
    let zxing_256_ok = zxing_256.as_deref() == Some(expected_payload);
    let zxing_stress_ok = zxing_stress.as_deref() == Some(expected_payload);
    let rxing_passed = zxing_native_ok && zxing_256_ok && zxing_stress_ok;

    let quirc_native_ok = quirc_native.as_deref() == Some(expected_payload);
    let quirc_256_ok = quirc_256.as_deref() == Some(expected_payload);
    let quirc_stress_ok = quirc_stress.as_deref() == Some(expected_payload);
    let rqrr_passed = quirc_native_ok && quirc_256_ok && quirc_stress_ok;

    // Golden Rule: rxing failure is always a hard abort.
    if !rxing_passed {
        return Err(VerifyError::DecodeFailed {
            reason: format!(
                "rxing failed optical verification (native={zxing_native_ok}, 256px={zxing_256_ok}, stress={zxing_stress_ok})"
            ),
            only_rqrr_failed: false,
        });
    }

    let mut warnings = Vec::new();
    match profile {
        VerifyProfile::Strict => {
            if !rqrr_passed {
                return Err(VerifyError::DecodeFailed {
                    reason: format!(
                        "rqrr strict check failed while rxing succeeded (native={quirc_native_ok}, 256px={quirc_256_ok}, stress={quirc_stress_ok})"
                    ),
                    only_rqrr_failed: true,
                });
            }
        }
        VerifyProfile::BrandedTolerant => {
            if !rqrr_passed {
                warnings.push(SpecWarning {
                    code: "WARN_RQRR_TOLERANT_FALLBACK".to_owned(),
                    message: format!(
                        "rxing passed all checks, but strict rqrr reported issues (native={quirc_native_ok}, 256px={quirc_256_ok}, stress={quirc_stress_ok})"
                    ),
                });
            }
        }
    }

    let report = VerificationReport {
        profile,
        verified_native: zxing_native_ok
            && (profile == VerifyProfile::BrandedTolerant || quirc_native_ok),
        verified_downscaled_256px: zxing_256_ok
            && (profile == VerifyProfile::BrandedTolerant || quirc_256_ok),
        verified_stress: zxing_stress_ok
            && (profile == VerifyProfile::BrandedTolerant || quirc_stress_ok),
        rqrr_passed,
        rxing_passed,
        warnings,
    };

    Ok(VerifiedArtifacts {
        static_svg: rendered.static_svg,
        interactive_svg: rendered.interactive_svg,
        png_bytes: rendered.png_bytes,
        webp_bytes: rendered.webp_bytes,
        report,
    })
}

/// Report returned by standalone verification of an existing file (`qr_verify`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExternalVerifyReport {
    /// Whether at least one decoder successfully decoded a QR payload.
    pub decoded: bool,
    /// Decoded payload string (if any).
    pub payload: Option<String>,
    /// Whether `payload` matched `expected_payload` (if provided).
    pub matches_expected: Option<bool>,
    /// Whether `rqrr` decoded a payload.
    pub rqrr_decoded: bool,
    /// Whether `rxing` decoded a payload.
    pub rxing_decoded: bool,
    /// Image width in pixels.
    pub width_px: u32,
    /// Image height in pixels.
    pub height_px: u32,
    /// Estimated dynamic range (`max_luma` - `min_luma`) / 255.0.
    pub luma_dynamic_range: f64,
}

/// Verifies an existing PNG, WebP, JPEG, or SVG file from raw bytes.
#[tracing::instrument(skip(bytes, fonts, expected_payload))]
pub fn verify_image_bytes(
    bytes: &[u8],
    hint_name: &str,
    expected_payload: Option<&str>,
    fonts: &FontRegistry,
) -> Result<ExternalVerifyReport, VerifyError> {
    if bytes.is_empty() || bytes.len() > MAX_LOGO_FILE_BYTES {
        return Err(VerifyError::InvalidInputImage {
            reason: format!(
                "file size {} bytes outside allowed bounds (1..={MAX_LOGO_FILE_BYTES})",
                bytes.len()
            ),
        });
    }

    let rgba = if is_svg_bytes(hint_name, bytes) {
        let raw_svg = std::str::from_utf8(bytes).map_err(|err| VerifyError::InvalidInputImage {
            reason: format!("SVG is not valid UTF-8: {err}"),
        })?;
        let static_svg = strip_svg_anchor_wrapper(raw_svg);
        rasterize_svg_str(&static_svg, 1024, fonts).map_err(|err| {
            VerifyError::InvalidInputImage {
                reason: format!("SVG rasterization failed: {err}"),
            }
        })?
    } else {
        let mut reader = ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|err| VerifyError::InvalidInputImage {
                reason: format!("unable to detect image format: {err}"),
            })?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_LOGO_DIMENSION_PX);
        limits.max_image_height = Some(MAX_LOGO_DIMENSION_PX);
        limits.max_alloc = Some(MAX_LOGO_DECODE_ALLOC_BYTES);
        reader.limits(limits);
        reader
            .decode()
            .map_err(|err| VerifyError::InvalidInputImage {
                reason: format!("image decode failed: {err}"),
            })?
            .to_rgba8()
    };

    let (width_px, height_px) = rgba.dimensions();
    let luma = rgba_to_luma(&rgba);
    let luma_dynamic_range = compute_luma_range(&luma);

    let (rx, rq) = decode_both(&luma);
    let rqrr_decoded = rq.is_some();
    let rxing_decoded = rx.is_some();
    let payload = rx.or(rq);
    let decoded = payload.is_some();
    let matches_expected = expected_payload.map(|exp| payload.as_deref() == Some(exp));

    Ok(ExternalVerifyReport {
        decoded,
        payload,
        matches_expected,
        rqrr_decoded,
        rxing_decoded,
        width_px,
        height_px,
        luma_dynamic_range,
    })
}

fn decode_both(luma: &GrayImage) -> (Option<String>, Option<String>) {
    (decode_rxing(luma), decode_rqrr(luma))
}

fn decode_rqrr(luma: &GrayImage) -> Option<String> {
    let w = usize::try_from(luma.width()).ok()?;
    let h = usize::try_from(luma.height()).ok()?;
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| {
        let ux = u32::try_from(x).unwrap_or(0);
        let uy = u32::try_from(y).unwrap_or(0);
        luma.get_pixel(ux, uy)[0]
    });
    let grids = prepared.detect_grids();
    for grid in grids {
        if let Ok((_meta, content)) = grid.decode() {
            return Some(content);
        }
    }
    None
}

fn decode_rxing(luma: &GrayImage) -> Option<String> {
    let source =
        Luma8LuminanceSource::new(luma.as_raw().clone(), luma.width(), luma.height()).ok()?;
    let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
    let mut reader = QRCodeReader::new();
    let hints = DecodeHints::default().with(rxing::DecodeHintValue::TryHarder(true));
    reader
        .decode_with_hints(&mut bitmap, &hints)
        .ok()
        .map(|res| res.getText().to_owned())
}

fn rgba_to_luma(rgba: &RgbaImage) -> GrayImage {
    let (width, height) = rgba.dimensions();
    let mut out = GrayImage::new(width, height);
    for (px_x, px_y, px) in rgba.enumerate_pixels() {
        // Composite over white if semi-transparent
        let alpha = f64::from(px[3]) / 255.0;
        let red = f64::from(px[0]) * alpha + 255.0 * (1.0 - alpha);
        let green = f64::from(px[1]) * alpha + 255.0 * (1.0 - alpha);
        let blue = f64::from(px[2]) * alpha + 255.0 * (1.0 - alpha);
        let luma_val = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "luminance is clamped to 0.0..=255.0"
        )]
        let byte = luma_val.round().clamp(0.0, 255.0) as u8;
        out.put_pixel(px_x, px_y, image::Luma([byte]));
    }
    out
}

fn downscale_to_width(luma: &GrayImage, target_w: u32) -> GrayImage {
    let (w, h) = luma.dimensions();
    if w <= target_w {
        return luma.clone();
    }
    let scale = f64::from(target_w) / f64::from(w);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "target height is positive and bounded by original height"
    )]
    let target_h = (f64::from(h) * scale).round().max(1.0) as u32;
    image::imageops::resize(luma, target_w, target_h, FilterType::CatmullRom)
}

fn reduce_contrast(luma: &GrayImage, factor: f64) -> GrayImage {
    let mut out = luma.clone();
    for px in out.pixels_mut() {
        let centered = (f64::from(px[0]) - 128.0) * factor + 128.0;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "adjusted pixel value is clamped to 0.0..=255.0"
        )]
        {
            px[0] = centered.round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

fn compute_luma_range(luma: &GrayImage) -> f64 {
    let mut min_v = u8::MAX;
    let mut max_v = u8::MIN;
    for px in luma.pixels() {
        min_v = min_v.min(px[0]);
        max_v = max_v.max(px[0]);
    }
    f64::from(max_v.saturating_sub(min_v)) / 255.0
}

fn is_svg_bytes(hint_name: &str, bytes: &[u8]) -> bool {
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

/// Strips outer SVG 2 `<a ...>` / `</a>` hyperlink wrappers so `usvg` (static SVG subset)
/// can rasterize interactive SVGs produced by `qr-forge`.
fn strip_svg_anchor_wrapper(svg: &str) -> String {
    let mut result = String::with_capacity(svg.len());
    let mut rest = svg;
    while let Some(pos) = rest.find("<a ") {
        if let Some(before) = rest.get(..pos) {
            result.push_str(before);
        }
        if let Some(after_tag) = rest
            .get(pos..)
            .and_then(|s| s.find('>').map(|end| pos + end + 1))
            && let Some(tail) = rest.get(after_tag..)
        {
            rest = tail;
        } else {
            break;
        }
    }
    result.push_str(rest);
    result.replace("</a>", "")
}

#[cfg(test)]
mod tests {
    use qr_core::color::RgbColor;
    use qr_core::knockout::encode_and_layout;
    use qr_core::spec::{
        BrandId, BrandMeta, BrandProfile, EyeInnerStyle, EyeOuterStyle, FrameConfig, FrameTemplate,
        GeometryConfig, LogoConfig, LogoContainerShape, ModuleStyle, OutputDefaults, OutputFormat,
        PaletteConfig, QrOverrides, ValidatedSpec,
    };
    use qr_render::builder::build_scene;
    use qr_render::raster::render_artifacts;

    use super::*;

    fn sample_profile() -> BrandProfile {
        BrandProfile {
            meta: BrandMeta {
                id: BrandId::parse("verify-test").unwrap(),
                description: "test".to_owned(),
            },
            palette: PaletteConfig {
                foreground: RgbColor::new(15, 23, 42),
                foreground_gradient_end: Some(RgbColor::new(29, 78, 216)),
                gradient_angle_deg: 45.0,
                background: RgbColor::new(255, 255, 255),
                eye_outer_color: Some(RgbColor::new(15, 23, 42)),
                eye_inner_color: Some(RgbColor::new(37, 99, 235)),
                allow_inverted: false,
            },
            geometry: GeometryConfig {
                module_style: ModuleStyle::Rounded,
                module_radius_ratio: 0.35,
                eye_outer_style: EyeOuterStyle::Rounded,
                eye_inner_style: EyeInnerStyle::Dot,
                quiet_zone_modules: 4,
                min_qr_version: Some(4),
            },
            logo: LogoConfig {
                enabled: false,
                path: None,
                max_area_ratio: 0.18,
                padding_modules: 1,
                container_shape: LogoContainerShape::None,
                container_bg: RgbColor::new(255, 255, 255),
            },
            frame: FrameConfig {
                template: FrameTemplate::CardBottomCta,
                border_color: RgbColor::new(226, 232, 240),
                cta_bg_color: RgbColor::new(15, 23, 42),
                cta_text_color: RgbColor::new(255, 255, 255),
                font_path: None,
                default_cta: "SCAN ME".to_owned(),
                corner_radius_px: 28,
                corner_badge_path: None,
                corner_badge_shape: LogoContainerShape::Circle,
                corner_badge_bg: RgbColor::new(255, 255, 255),
                corner_badge_size_px: 128,
            },
            output_defaults: OutputDefaults {
                embed_hyperlink: true,
                raster_size_px: 1024,
            },
        }
    }

    #[test]
    fn dual_engine_verifies_styled_qr_and_interactive_svg() {
        let fonts = FontRegistry::embedded_only();
        let profile = sample_profile();
        let payload = "https://example.com/qr-forge-verify";
        let spec = ValidatedSpec::build(payload, &profile, &QrOverrides::default()).unwrap();
        let layout = encode_and_layout(&spec).unwrap();
        let scene = build_scene(&spec, &layout, None, None, false, fonts.default_family());
        let rendered = render_artifacts(
            &scene,
            spec.raster_size_px,
            &[OutputFormat::Svg, OutputFormat::Png, OutputFormat::Webp],
            &fonts,
        )
        .unwrap();

        let verified = verify_and_seal(rendered, payload, VerifyProfile::Strict).unwrap();
        assert!(verified.report().verified_native);
        assert!(verified.report().verified_downscaled_256px);
        assert!(verified.report().verified_stress);
        assert!(verified.report().rqrr_passed);
        assert!(verified.report().rxing_passed);

        // Verify magic bytes
        let png = verified.png_bytes().unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let webp = verified.webp_bytes().unwrap();
        assert!(webp.starts_with(b"RIFF") && webp.get(8..12) == Some(b"WEBP".as_slice()));

        // Verify external interactive SVG decoding
        let ext_svg = verify_image_bytes(
            verified.interactive_svg().as_bytes(),
            "out.svg",
            Some(payload),
            &fonts,
        )
        .unwrap();
        assert!(ext_svg.decoded);
        assert_eq!(ext_svg.matches_expected, Some(true));
    }
}
