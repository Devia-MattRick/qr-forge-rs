//! Grid-aligned center logo knockout and automatic QR version scaling (ADR-006).

use crate::error::CoreError;
use crate::matrix::AnnotatedMatrix;
use crate::spec::{EccLevel, HARD_MAX_LOGO_AREA_RATIO, ValidatedSpec};

/// Grid-aligned rectangular knockout region in module coordinates `[x..x+width, y..y+height]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnockoutBox {
    /// Left module coordinate (inclusive).
    pub x: usize,
    /// Top module coordinate (inclusive).
    pub y: usize,
    /// Width in whole modules (including halo padding).
    pub width: usize,
    /// Height in whole modules (including halo padding).
    pub height: usize,
    /// Halo padding in modules on each side inside the knockout box.
    pub padding_modules: usize,
}

impl KnockoutBox {
    /// Returns `true` if coordinate `(mx, my)` lies inside the knockout region.
    pub const fn contains(&self, mx: usize, my: usize) -> bool {
        mx >= self.x && mx < self.x + self.width && my >= self.y && my < self.y + self.height
    }

    /// Returns the exact area ratio `(width * height) / matrix_size^2`.
    pub fn area_ratio(&self, matrix_size: usize) -> f64 {
        let total = matrix_size.saturating_mul(matrix_size);
        if total == 0 {
            return 0.0;
        }
        (self.width.saturating_mul(self.height)) as f64 / total as f64
    }
}

/// Result of encoding a `ValidatedSpec` into an `AnnotatedMatrix` with optional safe `KnockoutBox`.
#[derive(Debug, Clone)]
pub struct EncodedLayout {
    /// Semantic QR matrix.
    pub matrix: AnnotatedMatrix,
    /// Optional center logo knockout box guaranteed not to intersect any structural pattern.
    pub knockout: Option<KnockoutBox>,
    /// Exact ratio of matrix area occupied by the knockout box (`0.0` when no logo).
    pub logo_area_ratio: f64,
}

/// Encodes `spec` and computes a grid-aligned, structurally safe logo knockout box when enabled.
///
/// If a logo is enabled and the natural QR version cannot accommodate the knockout without
/// colliding with functional patterns (`Finder`, `Separator`, `Alignment`, `Timing`, `FormatInfo`,
/// `VersionInfo`), this function automatically escalates `min_qr_version` starting at version 4.
pub fn encode_and_layout(spec: &ValidatedSpec) -> Result<EncodedLayout, CoreError> {
    if !spec.logo.enabled {
        let min_v = spec.geometry.min_qr_version.unwrap_or(1);
        let matrix = AnnotatedMatrix::encode(spec.payload.as_str(), spec.ecc_level, min_v)?;
        return Ok(EncodedLayout {
            matrix,
            knockout: None,
            logo_area_ratio: 0.0,
        });
    }

    // Logo enabled -> ECC::H is already enforced by ValidatedSpec, auto-bump starts at >= 4.
    let start_version = spec.geometry.min_qr_version.unwrap_or(4).max(4);
    let max_ratio = spec.logo.max_area_ratio.min(HARD_MAX_LOGO_AREA_RATIO);
    let padding = usize::from(spec.logo.padding_modules);

    let mut current_version = start_version;
    while current_version <= 40 {
        let matrix = AnnotatedMatrix::encode(spec.payload.as_str(), EccLevel::H, current_version)?;
        let size = matrix.size();

        if let Some(kbox) = fit_safe_knockout(&matrix, max_ratio, padding) {
            let ratio = kbox.area_ratio(size);
            return Ok(EncodedLayout {
                matrix,
                knockout: Some(kbox),
                logo_area_ratio: ratio,
            });
        }

        // Advance past the encoded version (e.g. if payload already required v7, try v8 next).
        current_version = matrix.version().saturating_add(1);
    }

    Err(CoreError::LogoTooLarge {
        area_ratio: max_ratio,
        reason: "unable to place logo knockout without colliding with ISO/IEC 18004 structural patterns up to Version 40".to_owned(),
    })
}

/// Attempts to place the largest centered odd-sized (or parity-matched) square knockout box
/// within `max_ratio` that does not touch any structural pattern.
fn fit_safe_knockout(
    matrix: &AnnotatedMatrix,
    max_ratio: f64,
    padding: usize,
) -> Option<KnockoutBox> {
    let matrix_dim = matrix.size();
    let max_side_f = (max_ratio * (matrix_dim * matrix_dim) as f64)
        .sqrt()
        .floor();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "max_side_f is non-negative and bounded by matrix size <= 177"
    )]
    let mut box_side = max_side_f as usize;

    // QR matrix sizes are always odd (21 + 4*(v-1)), so odd side centers symmetrically.
    if box_side.is_multiple_of(2) && box_side > 0 {
        box_side -= 1;
    }

    let min_side = padding.saturating_mul(2).saturating_add(3);
    while box_side >= min_side {
        let origin = (matrix_dim - box_side) / 2;
        let candidate = KnockoutBox {
            x: origin,
            y: origin,
            width: box_side,
            height: box_side,
            padding_modules: padding,
        };
        if candidate.area_ratio(matrix_dim) <= max_ratio
            && !intersects_structural(matrix, candidate)
        {
            return Some(candidate);
        }
        box_side = box_side.saturating_sub(2);
    }

    None
}

fn intersects_structural(matrix: &AnnotatedMatrix, kbox: KnockoutBox) -> bool {
    for y in kbox.y..(kbox.y + kbox.height) {
        for x in kbox.x..(kbox.x + kbox.width) {
            if matrix.role(x, y).is_structural() {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::color::RgbColor;
    use crate::spec::{
        BrandId, BrandMeta, BrandProfile, FrameConfig, FrameTemplate, GeometryConfig, LogoConfig,
        LogoContainerShape, OutputDefaults, PaletteConfig, QrOverrides,
    };

    fn logo_profile() -> BrandProfile {
        BrandProfile {
            meta: BrandMeta {
                id: BrandId::parse("test-brand").unwrap(),
                description: "test".to_owned(),
            },
            palette: PaletteConfig {
                foreground: RgbColor::new(15, 23, 42),
                foreground_gradient_end: None,
                gradient_angle_deg: 45.0,
                background: RgbColor::new(255, 255, 255),
                eye_outer_color: None,
                eye_inner_color: None,
                allow_inverted: false,
            },
            geometry: GeometryConfig {
                module_style: crate::spec::ModuleStyle::Rounded,
                module_radius_ratio: 0.35,
                eye_outer_style: crate::spec::EyeOuterStyle::Rounded,
                eye_inner_style: crate::spec::EyeInnerStyle::Dot,
                quiet_zone_modules: 4,
                min_qr_version: None,
            },
            logo: LogoConfig {
                enabled: true,
                path: Some("logos/acme-mark.svg".to_owned()),
                max_area_ratio: 0.18,
                padding_modules: 1,
                container_shape: LogoContainerShape::Squircle,
                container_bg: RgbColor::new(255, 255, 255),
            },
            frame: FrameConfig {
                template: FrameTemplate::None,
                border_color: RgbColor::new(226, 232, 240),
                cta_bg_color: RgbColor::new(15, 23, 42),
                cta_text_color: RgbColor::new(255, 255, 255),
                font_path: None,
                default_cta: String::new(),
                corner_radius_px: 0,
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
    fn short_url_with_logo_auto_bumps_version_and_avoids_structural_patterns() {
        let profile = logo_profile();
        let spec =
            ValidatedSpec::build("https://a.co/1", &profile, &QrOverrides::default()).unwrap();
        let layout = encode_and_layout(&spec).unwrap();
        assert!(layout.matrix.version() >= 4);
        assert_eq!(layout.matrix.ecc(), EccLevel::H);
        let kbox = layout.knockout.unwrap();
        assert!(!intersects_structural(&layout.matrix, kbox));
        assert!(layout.logo_area_ratio <= 0.18);
    }

    proptest! {
        #[test]
        fn prop_knockout_never_touches_structural_patterns(
            slug in "[a-zA-Z0-9/_-]{1,420}"
        ) {
            let url = format!("https://example.com/{slug}");
            let profile = logo_profile();
            let spec = ValidatedSpec::build(&url, &profile, &QrOverrides::default()).unwrap();
            let layout = encode_and_layout(&spec).unwrap();
            prop_assert!(spec.geometry.quiet_zone_modules >= 4);
            let kbox = layout.knockout.unwrap();
            let mut removed = 0usize;
            for y in 0..layout.matrix.size() {
                for x in 0..layout.matrix.size() {
                    if kbox.contains(x, y) {
                        prop_assert!(!layout.matrix.role(x, y).is_structural());
                        removed += 1;
                    }
                }
            }
            let expected_ratio = removed as f64 / (layout.matrix.size() * layout.matrix.size()) as f64;
            prop_assert!((layout.logo_area_ratio - expected_ratio).abs() < 1e-12);
            prop_assert!(layout.logo_area_ratio <= 0.22);
        }
    }
}
