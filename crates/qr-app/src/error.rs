//! Unified application error taxonomy and JSON error envelope (Anti-Information Leakage).

use qr_core::error::CoreError;
use qr_render::error::RenderError;
use qr_verify::VerifyError;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Structured JSON error envelope shared by CLI (`--json`) and MCP (`CallToolResult::error`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ErrorEnvelope {
    /// Machine-readable error details.
    pub error: ErrorPayload,
}

/// Inner error payload for agent self-correction.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ErrorPayload {
    /// Stable error code (e.g. `ERR_LOW_CONTRAST`, `ERR_PATH_SANDBOX`, `ERR_FILE_EXISTS`).
    pub code: String,
    /// Sanitized human-readable message (never leaks host absolute paths or stack traces).
    pub message: String,
    /// Actionable remediation steps for 1-turn agent self-correction.
    pub remediation: Vec<String>,
    /// Whether retrying with adjusted parameters can succeed.
    pub retryable: bool,
}

/// Application-layer error combining domain, rendering, verification, and sandbox failures.
#[derive(Debug, Error)]
pub enum AppError {
    /// Domain invariant violation from `qr-core`.
    #[error(transparent)]
    Core(#[from] CoreError),

    /// Asset sanitization or rendering error from `qr-render`.
    #[error(transparent)]
    Render(#[from] RenderError),

    /// Dual-engine optical verification failure from `qr-verify`.
    #[error(transparent)]
    Verify(#[from] VerifyError),

    /// Sandbox path escape or forbidden path component.
    #[error("path `{requested}` is outside the allowed sandbox")]
    PathSandbox {
        /// Relative path string supplied by caller (never the host root).
        requested: String,
    },

    /// Destination file already exists and `overwrite` is `false`.
    #[error("output file `{file}` already exists and overwrite is disabled")]
    FileExists {
        /// Relative filename inside `--output-dir`.
        file: String,
    },

    /// Requested brand profile was not found in `--brands-dir`.
    #[error("brand profile `{brand_id}` was not found")]
    BrandNotFound {
        /// Requested brand identifier.
        brand_id: String,
    },

    /// TOML profile parse error.
    #[error("invalid TOML in brand profile `{brand_id}`: {detail}")]
    BrandParse {
        /// Brand identifier.
        brand_id: String,
        /// Parse error message.
        detail: String,
    },

    /// Internal I/O or runtime failure (sanitized before exposure).
    #[error("internal I/O error: {detail}")]
    Internal {
        /// Safe high-level detail.
        detail: String,
    },
}

impl AppError {
    /// Stable machine-readable error code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Core(e) => e.code().as_str(),
            Self::Render(e) => e.code(),
            Self::Verify(e) => e.code(),
            Self::PathSandbox { .. } => "ERR_PATH_SANDBOX",
            Self::FileExists { .. } => "ERR_FILE_EXISTS",
            Self::BrandNotFound { .. } => "ERR_BRAND_NOT_FOUND",
            Self::BrandParse { .. } => "ERR_INVALID_CONFIG",
            Self::Internal { .. } => "ERR_INTERNAL",
        }
    }

    /// Whether the caller can self-correct by modifying request arguments.
    pub const fn retryable(&self) -> bool {
        match self {
            Self::Core(e) => e.retryable(),
            Self::Render(_)
            | Self::Verify(_)
            | Self::PathSandbox { .. }
            | Self::FileExists { .. }
            | Self::BrandNotFound { .. } => true,
            Self::BrandParse { .. } | Self::Internal { .. } => false,
        }
    }

    /// Actionable remediation steps for AI agents.
    pub fn remediation(&self) -> Vec<String> {
        match self {
            Self::Core(e) => e.remediation(),
            Self::Render(e) => e.remediation(),
            Self::Verify(e) => e.remediation(),
            Self::PathSandbox { .. } => vec![
                "Use only relative paths listed by `qr_list_presets` (e.g. `logos/acme-mark.svg`) without `..`, symlinks, or leading `/`.".to_owned(),
            ],
            Self::FileExists { .. } => vec![
                "Set `overwrite: true` (or `--overwrite` in CLI) to replace existing files, or choose a new `output_basename`.".to_owned(),
            ],
            Self::BrandNotFound { .. } => vec![
                "Call `qr_list_presets` (or `qr-forge presets --json`) to discover available `brand_id` values.".to_owned(),
            ],
            Self::BrandParse { .. } => vec![
                "Fix the TOML syntax or unknown keys in the brand profile file.".to_owned(),
            ],
            Self::Internal { .. } => vec![
                "Check server stderr logs and verify directory permissions.".to_owned(),
            ],
        }
    }

    /// Converts this error into a sanitized JSON envelope.
    pub fn to_envelope(&self) -> ErrorEnvelope {
        ErrorEnvelope {
            error: ErrorPayload {
                code: self.code().to_owned(),
                message: self.to_string(),
                remediation: self.remediation(),
                retryable: self.retryable(),
            },
        }
    }
}
