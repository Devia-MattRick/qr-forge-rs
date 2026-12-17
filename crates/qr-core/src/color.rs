//! sRGB color parsing and WCAG 2.1 relative luminance / contrast ratio calculations.

use std::fmt;
use std::str::FromStr;

use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::CoreError;

/// Hard minimum WCAG 2.1 contrast ratio required for optical scannability.
pub const MIN_CONTRAST_RATIO: f64 = 4.5;
/// Optimal WCAG 2.1 contrast ratio threshold (below this emits a warning).
pub const OPTIMAL_CONTRAST_RATIO: f64 = 7.0;

/// Validated 24-bit sRGB color (`#RRGGBB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RgbColor {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
}

impl RgbColor {
    /// Creates an `RgbColor` from raw 8-bit channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Formats the color as uppercase `#RRGGBB`.
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    /// Computes WCAG 2.1 relative luminance in `[0.0, 1.0]`.
    pub fn relative_luminance(self) -> f64 {
        let r_lin = linearize_channel(self.r);
        let g_lin = linearize_channel(self.g);
        let b_lin = linearize_channel(self.b);
        0.2126 * r_lin + 0.7152 * g_lin + 0.0722 * b_lin
    }

    /// Computes the WCAG 2.1 contrast ratio in `[1.0, 21.0]` against another color.
    pub fn contrast_ratio(self, other: Self) -> f64 {
        let l1 = self.relative_luminance();
        let l2 = other.relative_luminance();
        let (bright, dark) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (bright + 0.05) / (dark + 0.05)
    }
}

fn linearize_channel(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

impl fmt::Display for RgbColor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl FromStr for RgbColor {
    type Err = CoreError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let hex = s.trim();
        let bytes = hex.as_bytes();
        if bytes.len() != 7 || bytes.first().copied() != Some(b'#') {
            return Err(CoreError::InvalidConfig {
                field: "color",
                reason: format!("expected `#RRGGBB` hex color, got `{s}`"),
            });
        }
        let r = u8::from_str_radix(&hex[1..3], 16).map_err(|err| CoreError::InvalidConfig {
            field: "color",
            reason: format!("invalid red hex channel in `{s}`: {err}"),
        })?;
        let g = u8::from_str_radix(&hex[3..5], 16).map_err(|err| CoreError::InvalidConfig {
            field: "color",
            reason: format!("invalid green hex channel in `{s}`: {err}"),
        })?;
        let b = u8::from_str_radix(&hex[5..7], 16).map_err(|err| CoreError::InvalidConfig {
            field: "color",
            reason: format!("invalid blue hex channel in `{s}`: {err}"),
        })?;
        Ok(Self { r, g, b })
    }
}

impl Serialize for RgbColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for RgbColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        raw.parse::<Self>().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for RgbColor {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        std::borrow::Cow::Borrowed("RgbColor")
    }

    fn json_schema(_gen: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^#[0-9A-Fa-f]{6}$",
            "description": "Hexadecimal sRGB color in #RRGGBB format (e.g. #0F172A)."
        })
    }
}

/// Validates contrast and polarity for foreground (plus optional gradient and eye colors) against background.
///
/// Returns the worst-case (minimum) WCAG 2.1 contrast ratio.
pub fn validate_palette_contrast(
    foreground: RgbColor,
    foreground_gradient_end: Option<RgbColor>,
    eye_outer: Option<RgbColor>,
    eye_inner: Option<RgbColor>,
    background: RgbColor,
    allow_inverted: bool,
) -> Result<f64, CoreError> {
    let bg_lum = background.relative_luminance();
    let mut candidates = Vec::with_capacity(4);
    candidates.push(("foreground", foreground));
    if let Some(end) = foreground_gradient_end {
        candidates.push(("foreground_gradient_end", end));
    }
    if let Some(outer) = eye_outer {
        candidates.push(("eye_outer_color", outer));
    }
    if let Some(inner) = eye_inner {
        candidates.push(("eye_inner_color", inner));
    }

    let mut min_ratio = f64::INFINITY;
    for (name, color) in candidates {
        let fg_lum = color.relative_luminance();
        let ratio = color.contrast_ratio(background);
        if !allow_inverted && bg_lum <= fg_lum {
            return Err(CoreError::LowContrast {
                ratio,
                detail: format!(
                    "`{name}` ({color}) is lighter than or equal to background ({background}) and `allow_inverted` is false"
                ),
            });
        }
        if ratio < MIN_CONTRAST_RATIO {
            return Err(CoreError::LowContrast {
                ratio,
                detail: format!(
                    "`{name}` ({color}) vs background ({background}) has contrast {ratio:.2}:1"
                ),
            });
        }
        if ratio < min_ratio {
            min_ratio = ratio;
        }
    }

    Ok(min_ratio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wcag_reference_vectors() {
        let black = RgbColor::new(0, 0, 0);
        let white = RgbColor::new(255, 255, 255);
        assert!((black.contrast_ratio(white) - 21.0).abs() < 1e-6);

        // WCAG AA boundary gray #767676 on white is ~4.54:1
        let gray: RgbColor = "#767676".parse().unwrap();
        let ratio = gray.contrast_ratio(white);
        assert!((4.5..4.6).contains(&ratio), "unexpected ratio: {ratio}");

        // #777777 on white is ~4.48:1 (must fail hard floor)
        let light_gray: RgbColor = "#777777".parse().unwrap();
        let err = validate_palette_contrast(light_gray, None, None, None, white, false);
        assert!(matches!(err, Err(CoreError::LowContrast { .. })));
    }

    #[test]
    fn gradient_uses_worst_case_contrast() {
        let dark: RgbColor = "#0F172A".parse().unwrap();
        let light_bad: RgbColor = "#94A3B8".parse().unwrap();
        let white = RgbColor::new(255, 255, 255);
        let res = validate_palette_contrast(dark, Some(light_bad), None, None, white, false);
        assert!(matches!(res, Err(CoreError::LowContrast { .. })));
    }

    #[test]
    fn polarity_blocks_inverted_by_default() {
        let white = RgbColor::new(255, 255, 255);
        let black = RgbColor::new(0, 0, 0);
        assert!(matches!(
            validate_palette_contrast(white, None, None, None, black, false),
            Err(CoreError::LowContrast { .. })
        ));
        assert!(validate_palette_contrast(white, None, None, None, black, true).is_ok());
    }
}
