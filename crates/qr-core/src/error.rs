//! Typed domain errors and machine-actionable remediation codes for `qr-core`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Stable machine-readable error codes shared across CLI and MCP interfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    /// Forbidden URL scheme or malformed URL payload.
    ErrInvalidUrl,
    /// Invalid identifier (`brand_id`, `output_basename`, or control chars).
    ErrInvalidIdentifier,
    /// WCAG 2.1 contrast below 4.5 or inverted polarity without opt-in.
    ErrLowContrast,
    /// Logo knockout exceeds hard cap (0.22) or collides with structural patterns.
    ErrLogoTooLarge,
    /// Invalid brand profile or override configuration.
    ErrInvalidConfig,
    /// ISO/IEC 18004 QR encoding failed (e.g., payload exceeds Version 40 capacity).
    ErrEncodeFailed,
}

impl ErrorCode {
    /// Returns the canonical wire string for this error code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ErrInvalidUrl => "ERR_INVALID_URL",
            Self::ErrInvalidIdentifier => "ERR_INVALID_IDENTIFIER",
            Self::ErrLowContrast => "ERR_LOW_CONTRAST",
            Self::ErrLogoTooLarge => "ERR_LOGO_TOO_LARGE",
            Self::ErrInvalidConfig => "ERR_INVALID_CONFIG",
            Self::ErrEncodeFailed => "ERR_ENCODE_FAILED",
        }
    }
}

/// Pure domain error emitted by `qr-core`.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Rejected URL or payload.
    #[error("invalid payload URL: {reason}")]
    InvalidUrl {
        /// Human-readable reason for rejection.
        reason: String,
    },

    /// Rejected identifier (`brand_id`, `output_basename`, or CTA text).
    #[error("invalid identifier `{field}`: {reason}")]
    InvalidIdentifier {
        /// Field name that failed validation.
        field: &'static str,
        /// Human-readable reason for rejection.
        reason: String,
    },

    /// Contrast ratio below WCAG 2.1 hard floor or disallowed inverted polarity.
    #[error("insufficient optical contrast ({ratio:.2}:1, minimum required 4.50:1): {detail}")]
    LowContrast {
        /// Worst-case WCAG 2.1 contrast ratio.
        ratio: f64,
        /// Specific contrast failure detail.
        detail: String,
    },

    /// Logo knockout exceeds hard cap or cannot fit without intersecting functional patterns.
    #[error("logo knockout violates optical guardrail: {reason}")]
    LogoTooLarge {
        /// Computed or requested area ratio.
        area_ratio: f64,
        /// Detailed explanation.
        reason: String,
    },

    /// Invalid configuration parameter in brand profile or overrides.
    #[error("invalid configuration for `{field}`: {reason}")]
    InvalidConfig {
        /// Configuration field name.
        field: &'static str,
        /// Detailed explanation.
        reason: String,
    },

    /// QR encoding error (capacity overflow).
    #[error("QR encoding failed: {reason}")]
    EncodeFailed {
        /// Detailed explanation.
        reason: String,
    },
}

impl CoreError {
    /// Returns the stable `ErrorCode` for this error.
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::InvalidUrl { .. } => ErrorCode::ErrInvalidUrl,
            Self::InvalidIdentifier { .. } => ErrorCode::ErrInvalidIdentifier,
            Self::LowContrast { .. } => ErrorCode::ErrLowContrast,
            Self::LogoTooLarge { .. } => ErrorCode::ErrLogoTooLarge,
            Self::InvalidConfig { .. } => ErrorCode::ErrInvalidConfig,
            Self::EncodeFailed { .. } => ErrorCode::ErrEncodeFailed,
        }
    }

    /// Returns whether an AI agent can self-correct by adjusting parameters and retrying.
    pub const fn retryable(&self) -> bool {
        true
    }

    /// Returns actionable remediation steps for AI agents.
    pub fn remediation(&self) -> Vec<String> {
        match self {
            Self::InvalidUrl { .. } => vec![
                "Provide a valid https:// URL without control characters.".to_owned(),
                "Avoid forbidden schemes such as javascript:, data:, or file:.".to_owned(),
            ],
            Self::InvalidIdentifier { field, .. } => vec![format!(
                "Use an ASCII alphanumeric identifier for `{field}` matching ^[a-zA-Z0-9][a-zA-Z0-9._-]{{0,127}}$ without leading '-' or path separators."
            )],
            Self::LowContrast { .. } => vec![
                "Darken `foreground` (and `foreground_gradient_end` if set) or lighten `background` to reach contrast >= 7.0:1 (hard minimum 4.5:1).".to_owned(),
                "Ensure background luminance is greater than foreground luminance unless `allow_inverted = true`.".to_owned(),
            ],
            Self::LogoTooLarge { .. } => vec![
                "Reduce `logo.max_area_ratio` to <= 0.18 (hard cap 0.22).".to_owned(),
                "Increase `geometry.min_qr_version` (e.g., to 5 or 6) or reduce `logo.padding_modules`.".to_owned(),
            ],
            Self::InvalidConfig { field, .. } => vec![format!(
                "Adjust `{field}` to a valid value within the documented range."
            )],
            Self::EncodeFailed { .. } => vec![
                "Shorten the payload URL or reduce error correction requirements (disable logo if ECC H overflows Version 40).".to_owned(),
            ],
        }
    }
}
