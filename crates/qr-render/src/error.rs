//! Typed errors for `qr-render`.

use thiserror::Error;

/// Rendering and asset sanitization errors.
#[derive(Debug, Error)]
pub enum RenderError {
    /// Input logo exceeds file size or pixel/memory anti-bomb limits, or contains unsafe SVG constructs.
    #[error("unsafe or oversized asset: {reason}")]
    AssetUnsafe {
        /// Detailed explanation.
        reason: String,
    },

    /// SVG parsing error in `usvg`.
    #[error("failed to parse SVG: {reason}")]
    SvgParse {
        /// Detailed explanation.
        reason: String,
    },

    /// Rasterization or image encoding failure.
    #[error("rasterization error: {reason}")]
    Raster {
        /// Detailed explanation.
        reason: String,
    },
}

impl RenderError {
    /// Stable wire error code.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::AssetUnsafe { .. } => "ERR_ASSET_UNSAFE",
            Self::SvgParse { .. } | Self::Raster { .. } => "ERR_RENDER_FAILED",
        }
    }

    /// Actionable remediation suggestions for AI agents.
    pub fn remediation(&self) -> Vec<String> {
        match self {
            Self::AssetUnsafe { .. } => vec![
                "Provide a clean vector SVG without <script>, event handlers, <foreignObject>, or external URLs.".to_owned(),
                "Ensure raster logos are <= 5 MiB on disk and <= 4096x4096 pixels.".to_owned(),
            ],
            Self::SvgParse { .. } | Self::Raster { .. } => vec![
                "Retry with a simpler logo or default profile, and ensure raster_size_px is within 256..=4096.".to_owned(),
            ],
        }
    }
}
