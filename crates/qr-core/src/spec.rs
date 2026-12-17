//! Domain configuration models, validated newtypes, and `ValidatedSpec`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::color::{OPTIMAL_CONTRAST_RATIO, RgbColor, validate_palette_contrast};
use crate::error::CoreError;
use crate::url_policy::{PayloadPolicy, ValidatedPayload};

/// Hard maximum logo knockout area ratio (22 % of matrix modules).
pub const HARD_MAX_LOGO_AREA_RATIO: f64 = 0.22;
/// Recommended logo knockout area ratio (18 % of matrix modules).
pub const RECOMMENDED_MAX_LOGO_AREA_RATIO: f64 = 0.18;
/// Minimum ISO/IEC 18004 quiet zone width in modules.
pub const MIN_QUIET_ZONE_MODULES: u8 = 4;

/// Validated brand identifier (`^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct BrandId(String);

impl BrandId {
    /// Parses and validates a brand identifier, rejecting leading `-`, path separators, and control chars.
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        validate_safe_ident(raw, "brand_id")?;
        Ok(Self(raw.to_owned()))
    }

    /// Returns the validated identifier string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for BrandId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for BrandId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("BrandId")
    }

    fn json_schema(_gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$",
            "description": "Brand profile identifier without path separators or leading '-'."
        })
    }
}

/// Validated output file basename (`^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$`, never starting with `-`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct SafeBasename(String);

impl SafeBasename {
    /// Parses and validates an output basename.
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        validate_safe_ident(raw, "output_basename")?;
        if raw.contains("..") {
            return Err(CoreError::InvalidIdentifier {
                field: "output_basename",
                reason: "must not contain `..`".to_owned(),
            });
        }
        Ok(Self(raw.to_owned()))
    }

    /// Returns the validated basename string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for SafeBasename {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Self::parse(&s).map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for SafeBasename {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("SafeBasename")
    }

    fn json_schema(_gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$",
            "description": "Output filename stem without extension, directory separators, or leading '-'."
        })
    }
}

fn validate_safe_ident(raw: &str, field: &'static str) -> Result<(), CoreError> {
    if raw.is_empty() || raw.len() > 128 {
        return Err(CoreError::InvalidIdentifier {
            field,
            reason: "length must be between 1 and 128 characters".to_owned(),
        });
    }
    let mut chars = raw.chars();
    let Some(first) = chars.next() else {
        return Err(CoreError::InvalidIdentifier {
            field,
            reason: "must not be empty".to_owned(),
        });
    };
    if !first.is_ascii_alphanumeric() {
        return Err(CoreError::InvalidIdentifier {
            field,
            reason: "must start with an ASCII letter or digit (leading '-' or '.' is forbidden)"
                .to_owned(),
        });
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return Err(CoreError::InvalidIdentifier {
            field,
            reason: "contains forbidden characters (allowed: ASCII alphanumeric, '.', '_', '-')"
                .to_owned(),
        });
    }
    Ok(())
}

/// Visual rendering style for data modules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum ModuleStyle {
    /// Crisp square modules.
    #[default]
    Square,
    /// Circular dot modules.
    Dots,
    /// Rounded rectangle modules controlled by `module_radius_ratio`.
    Rounded,
    /// Organically connected modules based on 4-way adjacency.
    Fluid,
}

/// Visual style for the outer 7×7 finder pattern ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EyeOuterStyle {
    /// Sharp square outer ring.
    #[default]
    Square,
    /// Circular outer ring.
    Circle,
    /// Rounded square outer ring.
    Rounded,
}

/// Visual style for the inner 3×3 finder pattern core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum EyeInnerStyle {
    /// Sharp square inner core.
    #[default]
    Square,
    /// Circular dot inner core.
    Dot,
    /// Rotated diamond inner core.
    Diamond,
}

/// Container shape drawn behind an embedded center logo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LogoContainerShape {
    /// No backing container shape.
    #[default]
    None,
    /// Square backing container.
    Square,
    /// Circular backing container.
    Circle,
    /// Superellipse/squircle backing container.
    Squircle,
}

/// Parametric decorative frame template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FrameTemplate {
    /// No outer frame (QR + quiet zone only).
    #[default]
    None,
    /// Minimal rounded border around the quiet zone.
    MinimalBorder,
    /// Branded card with bottom call-to-action pill/banner.
    CardBottomCta,
    /// Branded badge with top call-to-action banner.
    BadgeTopCta,
}

/// ISO/IEC 18004 error correction level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub enum EccLevel {
    /// Low (~7 % codeword recovery).
    L,
    /// Medium (~15 % codeword recovery).
    #[default]
    M,
    /// Quartile (~25 % codeword recovery).
    Q,
    /// High (~30 % codeword recovery; mandatory when logo is enabled).
    H,
}

impl EccLevel {
    /// Converts to `qrcodegen::QrCodeEcc`.
    pub const fn to_qrcodegen(self) -> qrcodegen::QrCodeEcc {
        match self {
            Self::L => qrcodegen::QrCodeEcc::Low,
            Self::M => qrcodegen::QrCodeEcc::Medium,
            Self::Q => qrcodegen::QrCodeEcc::Quartile,
            Self::H => qrcodegen::QrCodeEcc::High,
        }
    }
}

/// Supported artifact output formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    /// Scalable Vector Graphics (SVG 2).
    Svg,
    /// Portable Network Graphics (PNG).
    Png,
    /// WebP lossless/lossy raster format.
    Webp,
}

impl OutputFormat {
    /// File extension without leading dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Svg => "svg",
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }
}

/// Optical verification strictness profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum VerifyProfile {
    /// Both `rqrr` and `rxing` must decode identically at native, 256px, and 0.8px blur.
    #[default]
    Strict,
    /// `rxing` is mandatory; `rqrr` failures are reported as structured warnings.
    BrandedTolerant,
}

/// Brand metadata section in `brands/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrandMeta {
    /// Unique brand identifier.
    pub id: BrandId,
    /// Human-readable description of the brand profile.
    pub description: String,
}

/// Color palette section in `brands/*.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaletteConfig {
    /// Primary foreground color for QR modules.
    pub foreground: RgbColor,
    /// Optional linear gradient end color for modules.
    #[serde(default)]
    pub foreground_gradient_end: Option<RgbColor>,
    /// Linear gradient angle in degrees (default 45.0).
    #[serde(default = "default_gradient_angle")]
    pub gradient_angle_deg: f64,
    /// Background color for quiet zone and canvas.
    pub background: RgbColor,
    /// Optional color override for outer finder rings.
    #[serde(default)]
    pub eye_outer_color: Option<RgbColor>,
    /// Optional color override for inner finder cores.
    #[serde(default)]
    pub eye_inner_color: Option<RgbColor>,
    /// Explicitly allow light-on-dark polarity (default false).
    #[serde(default)]
    pub allow_inverted: bool,
}

const fn default_gradient_angle() -> f64 {
    45.0
}

/// Geometry section in `brands/*.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GeometryConfig {
    /// Data module rendering style.
    #[serde(default)]
    pub module_style: ModuleStyle,
    /// Corner radius ratio for `rounded` modules (`0.0..=0.5`).
    #[serde(default = "default_radius_ratio")]
    pub module_radius_ratio: f64,
    /// Outer finder ring style.
    #[serde(default)]
    pub eye_outer_style: EyeOuterStyle,
    /// Inner finder core style.
    #[serde(default)]
    pub eye_inner_style: EyeInnerStyle,
    /// Quiet zone width in modules (minimum 4).
    #[serde(default = "default_quiet_zone")]
    pub quiet_zone_modules: u8,
    /// Optional minimum QR version (`1..=40`).
    #[serde(default)]
    pub min_qr_version: Option<u8>,
}

const fn default_radius_ratio() -> f64 {
    0.35
}

const fn default_quiet_zone() -> u8 {
    MIN_QUIET_ZONE_MODULES
}

/// Logo configuration section in `brands/*.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LogoConfig {
    /// Whether center logo embedding is enabled.
    #[serde(default)]
    pub enabled: bool,
    /// Relative path to logo inside `--assets-dir` (e.g., `logos/acme-mark.svg`).
    #[serde(default)]
    pub path: Option<String>,
    /// Maximum module knockout area ratio (recommended `0.18`, hard cap `0.22`).
    #[serde(default = "default_max_area_ratio")]
    pub max_area_ratio: f64,
    /// Halo padding around logo in whole modules.
    #[serde(default = "default_logo_padding")]
    pub padding_modules: u8,
    /// Backing container shape behind the logo.
    #[serde(default)]
    pub container_shape: LogoContainerShape,
    /// Backing container fill color.
    #[serde(default = "default_white")]
    pub container_bg: RgbColor,
}

const fn default_max_area_ratio() -> f64 {
    RECOMMENDED_MAX_LOGO_AREA_RATIO
}

const fn default_logo_padding() -> u8 {
    1
}

const fn default_white() -> RgbColor {
    RgbColor::new(255, 255, 255)
}

/// Frame and CTA configuration section in `brands/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameConfig {
    /// Decorative frame template.
    #[serde(default)]
    pub template: FrameTemplate,
    /// Outer border color.
    #[serde(default = "default_border")]
    pub border_color: RgbColor,
    /// CTA banner background color.
    #[serde(default = "default_dark")]
    pub cta_bg_color: RgbColor,
    /// CTA text color.
    #[serde(default = "default_white")]
    pub cta_text_color: RgbColor,
    /// Relative path to local `.ttf`/`.otf` font inside `--assets-dir`.
    #[serde(default)]
    pub font_path: Option<String>,
    /// Default CTA label text.
    #[serde(default)]
    pub default_cta: String,
    /// Outer frame corner radius in pixels (reference 1024px canvas).
    #[serde(default)]
    pub corner_radius_px: u32,
    /// Optional relative path to a corner badge asset inside `--assets-dir` (rendered in the bottom-right corner).
    #[serde(default)]
    pub corner_badge_path: Option<String>,
    /// Backing container shape for the optional corner badge.
    #[serde(default = "default_corner_badge_shape")]
    pub corner_badge_shape: LogoContainerShape,
    /// Backing container fill color for the optional corner badge.
    #[serde(default = "default_white")]
    pub corner_badge_bg: RgbColor,
    /// Corner badge size in reference 1024px canvas pixels (`64..=180`, default `128`).
    #[serde(default = "default_corner_badge_size")]
    pub corner_badge_size_px: u32,
}

const fn default_corner_badge_shape() -> LogoContainerShape {
    LogoContainerShape::Circle
}

const fn default_corner_badge_size() -> u32 {
    128
}

const fn default_border() -> RgbColor {
    RgbColor::new(226, 232, 240)
}

const fn default_dark() -> RgbColor {
    RgbColor::new(15, 23, 42)
}

/// Default output settings in `brands/*.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OutputDefaults {
    /// Whether to wrap interactive SVG output in `<a href="...">`.
    #[serde(default = "default_true")]
    pub embed_hyperlink: bool,
    /// Default raster output dimension in pixels (`256..=4096`).
    #[serde(default = "default_raster_size")]
    pub raster_size_px: u32,
}

const fn default_true() -> bool {
    true
}

const fn default_raster_size() -> u32 {
    1024
}

/// Declarative brand profile loaded from `brands/*.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrandProfile {
    /// Brand metadata.
    pub meta: BrandMeta,
    /// Color palette.
    pub palette: PaletteConfig,
    /// QR module and finder geometry.
    pub geometry: GeometryConfig,
    /// Center logo configuration.
    pub logo: LogoConfig,
    /// Decorative frame and CTA typography.
    pub frame: FrameConfig,
    /// Default output parameters.
    pub output_defaults: OutputDefaults,
}

/// Optional per-request overrides (all fields `Option<T>` so omitted fields never clobber TOML defaults).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QrOverrides {
    /// Override CTA banner text (no control characters).
    #[serde(default)]
    pub cta_text: Option<String>,
    /// Override `<a href>` embedding in interactive SVG output.
    #[serde(default)]
    pub embed_hyperlink: Option<bool>,
    /// Override raster export size in pixels (`256..=4096`).
    #[serde(default)]
    pub raster_size_px: Option<u32>,
    /// Override relative logo path inside `--assets-dir` (empty string disables logo).
    #[serde(default)]
    pub logo_path: Option<String>,
    /// Override logo knockout area ratio (`0.04..=0.22`).
    #[serde(default)]
    pub logo_max_area_ratio: Option<f64>,
    /// Override error correction level (forced to `H` when logo is enabled).
    #[serde(default)]
    pub ecc_level: Option<EccLevel>,
    /// Override data module style.
    #[serde(default)]
    pub module_style: Option<ModuleStyle>,
    /// Override foreground color (`#RRGGBB`).
    #[serde(default)]
    pub foreground: Option<RgbColor>,
    /// Override background color (`#RRGGBB`).
    #[serde(default)]
    pub background: Option<RgbColor>,
    /// Override frame template.
    #[serde(default)]
    pub frame_template: Option<FrameTemplate>,
    /// Override optical verification strictness profile.
    #[serde(default)]
    pub verify_profile: Option<VerifyProfile>,
    /// Override URL/payload validation policy.
    #[serde(default)]
    pub payload_policy: Option<PayloadPolicy>,
}

/// Non-fatal optical or branding warning attached to a validated spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SpecWarning {
    /// Stable warning code.
    pub code: String,
    /// Human-readable warning message.
    pub message: String,
}

/// Fully validated, immutable specification ready for matrix encoding and rendering.
#[derive(Debug, Clone)]
pub struct ValidatedSpec {
    /// Validated payload to encode.
    pub payload: ValidatedPayload,
    /// Brand profile identifier.
    pub brand_id: BrandId,
    /// Validated color palette.
    pub palette: PaletteConfig,
    /// Validated geometry settings.
    pub geometry: GeometryConfig,
    /// Validated logo settings.
    pub logo: LogoConfig,
    /// Validated frame settings.
    pub frame: FrameConfig,
    /// Effective CTA text.
    pub cta_text: String,
    /// Whether interactive SVG output should include `<a href>`.
    pub embed_hyperlink: bool,
    /// Effective raster size in pixels (`256..=4096`).
    pub raster_size_px: u32,
    /// Effective error correction level (always `H` if logo is enabled).
    pub ecc_level: EccLevel,
    /// Optical verification strictness profile.
    pub verify_profile: VerifyProfile,
    /// Worst-case WCAG 2.1 contrast ratio across palette foregrounds.
    pub min_contrast_ratio: f64,
    /// Non-fatal warnings emitted during validation.
    pub warnings: Vec<SpecWarning>,
}

impl ValidatedSpec {
    /// Merges `profile` with `overrides` and validates every optical and security invariant.
    #[expect(
        clippy::too_many_lines,
        reason = "linear sequential validation of all domain invariants in one cohesive boundary"
    )]
    pub fn build(
        raw_payload: &str,
        profile: &BrandProfile,
        overrides: &QrOverrides,
    ) -> Result<Self, CoreError> {
        let policy = overrides.payload_policy.unwrap_or_default();
        let payload = ValidatedPayload::parse(raw_payload, policy)?;

        let mut palette = profile.palette.clone();
        if let Some(fg) = overrides.foreground {
            palette.foreground = fg;
        }
        if let Some(bg) = overrides.background {
            palette.background = bg;
        }

        let min_contrast_ratio = validate_palette_contrast(
            palette.foreground,
            palette.foreground_gradient_end,
            palette.eye_outer_color,
            palette.eye_inner_color,
            palette.background,
            palette.allow_inverted,
        )?;

        let mut warnings = Vec::new();
        if min_contrast_ratio < OPTIMAL_CONTRAST_RATIO {
            warnings.push(SpecWarning {
                code: "WARN_MARGINAL_CONTRAST".to_owned(),
                message: format!(
                    "contrast ratio {min_contrast_ratio:.2}:1 is below optimal 7.0:1 threshold"
                ),
            });
        }

        let mut geometry = profile.geometry.clone();
        if let Some(style) = overrides.module_style {
            geometry.module_style = style;
        }
        if geometry.quiet_zone_modules < MIN_QUIET_ZONE_MODULES {
            return Err(CoreError::InvalidConfig {
                field: "geometry.quiet_zone_modules",
                reason: format!(
                    "quiet zone must be at least {MIN_QUIET_ZONE_MODULES} modules (got {})",
                    geometry.quiet_zone_modules
                ),
            });
        }
        if !(0.0..=0.5).contains(&geometry.module_radius_ratio)
            || !geometry.module_radius_ratio.is_finite()
        {
            return Err(CoreError::InvalidConfig {
                field: "geometry.module_radius_ratio",
                reason: "must be finite and within 0.0..=0.5".to_owned(),
            });
        }
        if let Some(min_v) = geometry.min_qr_version
            && !(1..=40).contains(&min_v)
        {
            return Err(CoreError::InvalidConfig {
                field: "geometry.min_qr_version",
                reason: format!("QR version must be in 1..=40 (got {min_v})"),
            });
        }

        let mut logo = profile.logo.clone();
        if let Some(override_logo) = &overrides.logo_path {
            if override_logo.trim().is_empty() {
                logo.enabled = false;
                logo.path = None;
            } else {
                logo.enabled = true;
                logo.path = Some(override_logo.clone());
            }
        }
        if let Some(ratio) = overrides.logo_max_area_ratio {
            logo.max_area_ratio = ratio;
        }
        if logo.enabled {
            if logo.path.as_deref().is_none_or(|p| p.trim().is_empty()) {
                return Err(CoreError::InvalidConfig {
                    field: "logo.path",
                    reason: "logo is enabled but `logo.path` is empty".to_owned(),
                });
            }
            if !logo.max_area_ratio.is_finite()
                || logo.max_area_ratio <= 0.0
                || logo.max_area_ratio > HARD_MAX_LOGO_AREA_RATIO
            {
                return Err(CoreError::LogoTooLarge {
                    area_ratio: logo.max_area_ratio,
                    reason: format!(
                        "requested max_area_ratio {:.3} exceeds hard cap {:.2}",
                        logo.max_area_ratio, HARD_MAX_LOGO_AREA_RATIO
                    ),
                });
            }
            if logo.max_area_ratio > RECOMMENDED_MAX_LOGO_AREA_RATIO {
                warnings.push(SpecWarning {
                    code: "WARN_LOGO_AREA_HIGH".to_owned(),
                    message: format!(
                        "logo max_area_ratio {:.3} exceeds recommended 0.18",
                        logo.max_area_ratio
                    ),
                });
            }
        }

        let mut frame = profile.frame.clone();
        if let Some(tmpl) = overrides.frame_template {
            frame.template = tmpl;
        }
        let cta_text = overrides
            .cta_text
            .clone()
            .unwrap_or_else(|| frame.default_cta.clone());
        if cta_text.chars().any(char::is_control) {
            return Err(CoreError::InvalidIdentifier {
                field: "cta_text",
                reason: "CTA text must not contain control characters".to_owned(),
            });
        }
        if cta_text.len() > 64 {
            return Err(CoreError::InvalidConfig {
                field: "cta_text",
                reason: "CTA text must be at most 64 bytes".to_owned(),
            });
        }
        if frame
            .corner_badge_path
            .as_deref()
            .is_some_and(|p| !p.trim().is_empty())
            && !(64..=180).contains(&frame.corner_badge_size_px)
        {
            return Err(CoreError::InvalidConfig {
                field: "frame.corner_badge_size_px",
                reason: format!(
                    "corner_badge_size_px must be within 64..=180 (got {})",
                    frame.corner_badge_size_px
                ),
            });
        }

        let raster_size_px = overrides
            .raster_size_px
            .unwrap_or(profile.output_defaults.raster_size_px);
        if !(256..=4096).contains(&raster_size_px) {
            return Err(CoreError::InvalidConfig {
                field: "raster_size_px",
                reason: format!("raster_size_px must be within 256..=4096 (got {raster_size_px})"),
            });
        }

        let embed_hyperlink = overrides
            .embed_hyperlink
            .unwrap_or(profile.output_defaults.embed_hyperlink);

        // Force ECC = H whenever logo knockout is enabled (ADR-006 / RF-05).
        let requested_ecc = overrides.ecc_level.unwrap_or(EccLevel::M);
        let ecc_level = if logo.enabled {
            if requested_ecc != EccLevel::H && overrides.ecc_level.is_some() {
                warnings.push(SpecWarning {
                    code: "WARN_ECC_FORCED_HIGH".to_owned(),
                    message: "ECC level was automatically elevated to H because logo embedding is enabled"
                        .to_owned(),
                });
            }
            EccLevel::H
        } else {
            requested_ecc
        };

        let verify_profile = overrides.verify_profile.unwrap_or_default();

        Ok(Self {
            payload,
            brand_id: profile.meta.id.clone(),
            palette,
            geometry,
            logo,
            frame,
            cta_text,
            embed_hyperlink,
            raster_size_px,
            ecc_level,
            verify_profile,
            min_contrast_ratio,
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_ident_rejects_flag_injection_and_traversal() {
        assert!(SafeBasename::parse("campaign-q2_01").is_ok());
        for bad in [
            "-rf", "--help", "../etc", "a/b", "a\\b", ".hidden", "", "a\nb",
        ] {
            assert!(
                SafeBasename::parse(bad).is_err(),
                "expected rejection for `{bad}`"
            );
        }
    }
}
