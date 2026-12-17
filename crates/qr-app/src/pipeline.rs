//! 5-stage deterministic orchestration pipeline shared by CLI, Batch, and MCP server.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use qr_core::knockout::encode_and_layout;
use qr_core::spec::{
    BrandId, EccLevel, OutputFormat, QrOverrides, SafeBasename, SpecWarning, ValidatedSpec,
};
use qr_render::builder::build_scene;
use qr_render::fonts::FontRegistry;
use qr_render::raster::render_artifacts;
use qr_render::sanitizer::{AssetSanitizer, RawLogoAsset};
use qr_verify::{ExternalVerifyReport, verify_and_seal, verify_image_bytes};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::sandbox::{BrandSummary, SandboxEnv};

/// Request parameters for generating and optically verifying a branded QR code.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GenerateRequest {
    /// Target URL (`https://...` by default) or payload string to encode.
    pub payload: String,
    /// Brand profile identifier from `qr_list_presets` (e.g. `default`, `acme-corporate`).
    pub brand_id: BrandId,
    /// Output filename stem without extension or path separators (e.g. `campaign-q2`).
    pub output_basename: SafeBasename,
    /// Requested output formats (defaults to `["svg", "png"]` when omitted).
    #[serde(default)]
    pub formats: Option<Vec<OutputFormat>>,
    /// Optional parameter overrides (omitted fields inherit the brand TOML profile).
    #[serde(default)]
    pub overrides: Option<QrOverrides>,
    /// Allow replacing existing files in `--output-dir` (default `false` -> `ERR_FILE_EXISTS`).
    #[serde(default)]
    pub overwrite: Option<bool>,
    /// Run all 5 stages including dual-engine verification without writing files to disk.
    #[serde(default)]
    pub dry_run: Option<bool>,
    /// Include a Base64 PNG preview in the response (default `false` to save agent tokens).
    #[serde(default)]
    pub include_preview: Option<bool>,
    /// Render diagnostic visual overlay (CLI/debug only; never for production distribution).
    #[serde(default)]
    pub debug_overlay: Option<bool>,
}

/// Optical and geometric metrics returned on successful generation.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GenerationMetrics {
    /// Encoded payload string.
    pub payload: String,
    /// Selected ISO/IEC 18004 QR version (`1..=40`).
    pub qr_version: u8,
    /// Matrix width/height in modules.
    pub matrix_size: usize,
    /// Effective error correction level.
    pub ecc_level: EccLevel,
    /// Exact logo knockout area ratio (`0.0` if no logo).
    pub logo_area_ratio: f64,
    /// Worst-case WCAG 2.1 contrast ratio.
    pub min_contrast_ratio: f64,
    /// Whether native resolution passed dual-engine verification.
    pub verified_native: bool,
    /// Whether 256px downscaled image passed dual-engine verification.
    pub verified_downscaled_256px: bool,
    /// Whether stress pass (blur/contrast) passed dual-engine verification.
    pub verified_stress: bool,
    /// Total pipeline duration in milliseconds.
    pub duration_ms: u64,
}

/// Successful generation response (`structuredContent` + CLI `--json`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct GenerateResponse {
    /// Always `"ok"`.
    pub status: String,
    /// Whether this execution was a dry run (no files written).
    pub dry_run: bool,
    /// Map of format (`svg`, `png`, `webp`) to relative filename written inside `--output-dir`.
    pub outputs: BTreeMap<String, String>,
    /// Optical, geometric, and timing metrics.
    pub metrics: GenerationMetrics,
    /// Non-fatal optical or configuration warnings.
    pub warnings: Vec<SpecWarning>,
    /// Optional Base64-encoded PNG preview (only present when `include_preview: true`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview_png_base64: Option<String>,
}

/// Output of `qr_list_presets` / `qr-forge presets`.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PresetsResponse {
    /// Available brand profiles in `--brands-dir`.
    pub brands: Vec<BrandSummary>,
    /// Available logo files in `--assets-dir/logos`.
    pub logos: Vec<String>,
    /// Available local font files in `--assets-dir/fonts`.
    pub fonts: Vec<String>,
    /// Supported decorative frame templates.
    pub frame_templates: Vec<String>,
}

/// Request parameters for standalone verification (`qr_verify` / `qr-forge verify`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyRequest {
    /// Relative path to an image/SVG file inside `--output-dir`.
    pub file_path: String,
    /// Optional expected payload for exact byte-for-byte comparison.
    #[serde(default)]
    pub expected_payload: Option<String>,
}

/// Response for standalone QR file verification.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct VerifyResponse {
    /// Always `"ok"` when the file could be read and analyzed.
    pub status: String,
    /// Relative file path verified.
    pub file_path: String,
    /// Detailed optical decoding report.
    pub report: ExternalVerifyReport,
}

/// Stateless, thread-safe orchestration engine holding shared immutable resources.
#[derive(Debug, Clone)]
pub struct AppEngine {
    sandbox: Arc<SandboxEnv>,
    fonts: Arc<FontRegistry>,
    sanitizer: Arc<AssetSanitizer>,
}

impl AppEngine {
    /// Initializes the engine, preloading local fonts from `--assets-dir/fonts` + embedded Inter font.
    pub fn new(sandbox: SandboxEnv) -> Self {
        let extra_fonts = sandbox.load_extra_fonts();
        let fonts = Arc::new(FontRegistry::new(extra_fonts));
        Self {
            sandbox: Arc::new(sandbox),
            fonts,
            sanitizer: Arc::new(AssetSanitizer::new()),
        }
    }

    /// Lists available presets, logos, fonts, and frame templates.
    pub fn list_presets(&self) -> Result<PresetsResponse, AppError> {
        let brands = self.sandbox.list_brands()?;
        let logos = self.sandbox.list_assets_in("logos");
        let fonts = self.sandbox.list_assets_in("fonts");
        let frame_templates = vec![
            "none".to_owned(),
            "minimal-border".to_owned(),
            "card-bottom-cta".to_owned(),
            "badge-top-cta".to_owned(),
        ];
        Ok(PresetsResponse {
            brands,
            logos,
            fonts,
            frame_templates,
        })
    }

    /// Executes the full 5-stage deterministic pipeline and commits only after `VerifiedArtifacts` is sealed.
    #[tracing::instrument(skip(self, req), fields(brand = %req.brand_id.as_str(), dry_run = req.dry_run.unwrap_or(false)))]
    pub fn generate(&self, req: &GenerateRequest) -> Result<GenerateResponse, AppError> {
        let started = Instant::now();

        // Stage 1: Load profile, merge overrides, validate invariants
        let profile = self.sandbox.load_brand(&req.brand_id)?;
        let overrides = req.overrides.clone().unwrap_or_default();
        let spec = ValidatedSpec::build(&req.payload, &profile, &overrides)?;

        let formats = req
            .formats
            .clone()
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| vec![OutputFormat::Svg, OutputFormat::Png]);
        let overwrite = req.overwrite.unwrap_or(false);
        let dry_run = req.dry_run.unwrap_or(false);
        let include_preview = req.include_preview.unwrap_or(false);
        let debug_overlay = req.debug_overlay.unwrap_or(false);

        // Stage 2: ISO/IEC 18004 encoding + semantic classification + grid-aligned knockout
        let layout = encode_and_layout(&spec)?;

        // Stage 3: Asset sanitization + dual-emission VectorScene
        let sanitized_logo = if spec.logo.enabled {
            let rel_logo = spec.logo.path.as_deref().ok_or_else(|| {
                AppError::Core(qr_core::error::CoreError::InvalidConfig {
                    field: "logo.path",
                    reason: "logo enabled without path".to_owned(),
                })
            })?;
            Some(self.sanitize_asset(
                rel_logo,
                spec.logo.container_shape,
                spec.logo.container_bg,
            )?)
        } else {
            None
        };

        let sanitized_corner_badge = match spec
            .frame
            .corner_badge_path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
        {
            Some(rel_badge) => Some(self.sanitize_asset(
                rel_badge,
                spec.frame.corner_badge_shape,
                spec.frame.corner_badge_bg,
            )?),
            None => None,
        };

        let font_family = self.fonts.resolve_family(spec.frame.font_path.as_deref());
        let scene = build_scene(
            &spec,
            &layout,
            sanitized_logo.as_ref(),
            sanitized_corner_badge.as_ref(),
            debug_overlay,
            font_family,
        );

        // Stage 4: Deterministic in-memory rasterization
        let mut render_formats = formats.clone();
        if include_preview && !render_formats.contains(&OutputFormat::Png) {
            render_formats.push(OutputFormat::Png);
        }
        let rendered = render_artifacts(&scene, spec.raster_size_px, &render_formats, &self.fonts)?;

        // Stage 5: Closed-loop dual-engine optical verification -> VerifiedArtifacts typestate
        let verified = verify_and_seal(rendered, spec.payload.as_str(), spec.verify_profile)?;

        // Commit to sandbox ONLY when not dry_run, using sealed VerifiedArtifacts
        let outputs = if dry_run {
            BTreeMap::new()
        } else {
            self.sandbox
                .commit_to_sandbox(&verified, &req.output_basename, &formats, overwrite)?
        };

        let preview_png_base64 = if include_preview {
            verified.png_bytes().map(|b| BASE64_STD.encode(b))
        } else {
            None
        };

        let mut warnings = spec.warnings;
        warnings.extend(verified.report().warnings.clone());

        let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);

        Ok(GenerateResponse {
            status: "ok".to_owned(),
            dry_run,
            outputs,
            metrics: GenerationMetrics {
                payload: spec.payload.as_str().to_owned(),
                qr_version: layout.matrix.version(),
                matrix_size: layout.matrix.size(),
                ecc_level: layout.matrix.ecc(),
                logo_area_ratio: layout.logo_area_ratio,
                min_contrast_ratio: spec.min_contrast_ratio,
                verified_native: verified.report().verified_native,
                verified_downscaled_256px: verified.report().verified_downscaled_256px,
                verified_stress: verified.report().verified_stress,
                duration_ms,
            },
            warnings,
            preview_png_base64,
        })
    }

    /// Verifies an existing QR artifact inside `--output-dir`.
    #[tracing::instrument(skip(self, req), fields(file = %req.file_path))]
    pub fn verify(&self, req: &VerifyRequest) -> Result<VerifyResponse, AppError> {
        let bytes = self.sandbox.read_output_file(&req.file_path)?;
        let report = verify_image_bytes(
            &bytes,
            &req.file_path,
            req.expected_payload.as_deref(),
            &self.fonts,
        )?;
        Ok(VerifyResponse {
            status: "ok".to_owned(),
            file_path: req.file_path.clone(),
            report,
        })
    }

    fn sanitize_asset(
        &self,
        rel_path: &str,
        shape: qr_core::spec::LogoContainerShape,
        bg: qr_core::color::RgbColor,
    ) -> Result<qr_render::sanitizer::SanitizedLogo, AppError> {
        let bytes = self.sandbox.read_asset(rel_path)?;
        let raw_asset = RawLogoAsset {
            hint_name: rel_path.to_owned(),
            bytes,
        };
        Ok(self.sanitizer.sanitize(&raw_asset, 512, shape, bg)?)
    }
}
