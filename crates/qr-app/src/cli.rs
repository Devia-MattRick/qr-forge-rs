//! Dual CLI interface (`clap` v4) with global `--json`, `--dry-run`, `--overwrite`, `batch`, and `describe`.
//!
//! Exit codes:
//! - `0`: Full success
//! - `1`: Operational or domain guardrail failure
//! - `2`: CLI argument/usage error (`clap`)
//! - `3`: Partial success in `batch` mode

use std::io::{BufRead as _, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use clap::{Parser, Subcommand, ValueEnum};
use qr_core::spec::{
    BrandId, EccLevel, FrameTemplate, ModuleStyle, OutputFormat, SafeBasename, VerifyProfile,
};
use serde::{Deserialize, Serialize};
use tracing_subscriber::EnvFilter;

use crate::error::AppError;
use crate::mcp::{ListPresetsInput, draft2020_schema_map, serve_stdio};
use crate::pipeline::{
    AppEngine, GenerateRequest, GenerateResponse, PresetsResponse, VerifyRequest, VerifyResponse,
};
use crate::sandbox::SandboxEnv;

/// Deterministic offline branded QR generator with optical verification and MCP support.
#[derive(Debug, Parser)]
#[command(name = "qr-forge", version, about)]
pub struct Cli {
    /// Emit machine-readable JSON on stdout (overrides `--output`).
    #[arg(long, global = true)]
    pub json: bool,

    /// Output format for CLI commands (`human`, `json`, `ndjson`).
    #[arg(long, global = true, value_enum, default_value_t = CliOutputMode::Human)]
    pub output: CliOutputMode,

    /// Directory containing declarative `brands/*.toml` profiles.
    #[arg(long, global = true, default_value = "brands")]
    pub brands_dir: PathBuf,

    /// Directory containing approved `logos/` and `fonts/` assets.
    #[arg(long, global = true, default_value = "assets")]
    pub assets_dir: PathBuf,

    /// Sandboxed output directory for generated QR artifacts.
    #[arg(long, global = true, default_value = "out")]
    pub output_dir: PathBuf,

    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Command,
}

/// CLI output serialization format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliOutputMode {
    /// Concise human-readable text.
    Human,
    /// Single structured JSON object on stdout.
    Json,
    /// Newline-delimited JSON (streaming for `batch`).
    Ndjson,
}

/// Available `qr-forge` subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// List available brand profiles, logos, local fonts, and frame templates.
    Presets,

    /// Generate and optically verify a branded QR code.
    Generate {
        /// Target URL (`https://...`) or payload to encode.
        #[arg(long)]
        payload: String,

        /// Brand profile identifier (e.g. `default`, `acme-corporate`).
        #[arg(long, default_value = "default")]
        brand: String,

        /// Output filename stem without extension (e.g. `campaign-q2`).
        #[arg(long)]
        out: String,

        /// Comma-separated output formats (`svg`, `png`, `webp`).
        #[arg(long, value_delimiter = ',', default_values = ["svg", "png"])]
        format: Vec<CliFormat>,

        /// Override CTA banner text.
        #[arg(long)]
        cta_text: Option<String>,

        /// Override raster size in pixels (`256..=4096`).
        #[arg(long)]
        size_px: Option<u32>,

        /// Override data module style.
        #[arg(long, value_enum)]
        module_style: Option<CliModuleStyle>,

        /// Override frame template.
        #[arg(long, value_enum)]
        frame: Option<CliFrameTemplate>,

        /// Override ECC level (`L`, `M`, `Q`, `H`).
        #[arg(long, value_enum)]
        ecc: Option<CliEcc>,

        /// Override verification strictness profile (`strict`, `branded-tolerant`).
        #[arg(long, value_enum)]
        verify_profile: Option<CliVerifyProfile>,

        /// Allow overwriting existing files in `--output-dir`.
        #[arg(long)]
        overwrite: bool,

        /// Execute all 5 stages including verification without writing files to disk.
        #[arg(long)]
        dry_run: bool,

        /// Render semi-transparent diagnostic overlay (green/blue/red/yellow).
        #[arg(long)]
        debug_overlay: bool,
    },

    /// Audit an existing QR image/SVG inside `--output-dir` using `rqrr` + `rxing`.
    Verify {
        /// Relative path inside `--output-dir` (e.g. `campaign-q2.png`).
        #[arg(long)]
        file: String,

        /// Optional expected payload for exact byte-for-byte comparison.
        #[arg(long)]
        expected: Option<String>,
    },

    /// Process a JSONL batch of QR generation requests in parallel (exit 3 on partial success).
    Batch {
        /// Path to input JSONL file (one `GenerateRequest` JSON object per line, or `-` for stdin).
        #[arg(long)]
        input: PathBuf,

        /// Maximum parallel worker threads (defaults to CPU count).
        #[arg(long)]
        jobs: Option<usize>,

        /// Allow overwriting existing files in `--output-dir`.
        #[arg(long)]
        overwrite: bool,

        /// Validate and verify every line without writing files to disk.
        #[arg(long)]
        dry_run: bool,
    },

    /// Emit machine-readable CLI/MCP schema introspection (`schema_version: "v1"`).
    Describe,

    /// Start the Model Context Protocol (MCP) server over `stdio` (JSON-RPC 2.0).
    Mcp,
}

/// CLI wrapper for `OutputFormat`.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliFormat {
    /// SVG 2 vector.
    Svg,
    /// PNG raster.
    Png,
    /// WebP raster.
    Webp,
}

impl From<CliFormat> for OutputFormat {
    fn from(value: CliFormat) -> Self {
        match value {
            CliFormat::Svg => Self::Svg,
            CliFormat::Png => Self::Png,
            CliFormat::Webp => Self::Webp,
        }
    }
}

/// CLI wrapper for `ModuleStyle`.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliModuleStyle {
    /// Square modules.
    Square,
    /// Circular dot modules.
    Dots,
    /// Rounded rectangle modules.
    Rounded,
    /// Organically connected modules.
    Fluid,
}

impl From<CliModuleStyle> for ModuleStyle {
    fn from(value: CliModuleStyle) -> Self {
        match value {
            CliModuleStyle::Square => Self::Square,
            CliModuleStyle::Dots => Self::Dots,
            CliModuleStyle::Rounded => Self::Rounded,
            CliModuleStyle::Fluid => Self::Fluid,
        }
    }
}

/// CLI wrapper for `FrameTemplate`.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliFrameTemplate {
    /// No outer frame.
    None,
    /// Minimal rounded border.
    MinimalBorder,
    /// Card with bottom CTA banner.
    CardBottomCta,
    /// Badge with top CTA banner.
    BadgeTopCta,
}

impl From<CliFrameTemplate> for FrameTemplate {
    fn from(value: CliFrameTemplate) -> Self {
        match value {
            CliFrameTemplate::None => Self::None,
            CliFrameTemplate::MinimalBorder => Self::MinimalBorder,
            CliFrameTemplate::CardBottomCta => Self::CardBottomCta,
            CliFrameTemplate::BadgeTopCta => Self::BadgeTopCta,
        }
    }
}

/// CLI wrapper for `EccLevel`.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliEcc {
    /// Low (~7%).
    L,
    /// Medium (~15%).
    M,
    /// Quartile (~25%).
    Q,
    /// High (~30%).
    H,
}

impl From<CliEcc> for EccLevel {
    fn from(value: CliEcc) -> Self {
        match value {
            CliEcc::L => Self::L,
            CliEcc::M => Self::M,
            CliEcc::Q => Self::Q,
            CliEcc::H => Self::H,
        }
    }
}

/// CLI wrapper for `VerifyProfile`.
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliVerifyProfile {
    /// Both `rqrr` and `rxing` required.
    Strict,
    /// `rxing` required, `rqrr` reported as warning.
    BrandedTolerant,
}

impl From<CliVerifyProfile> for VerifyProfile {
    fn from(value: CliVerifyProfile) -> Self {
        match value {
            CliVerifyProfile::Strict => Self::Strict,
            CliVerifyProfile::BrandedTolerant => Self::BrandedTolerant,
        }
    }
}

/// Per-line batch audit record emitted as NDJSON or aggregated JSON.
#[derive(Debug, Serialize, Deserialize)]
struct BatchRecord {
    line: usize,
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<GenerateResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<crate::error::ErrorPayload>,
}

/// Executes the parsed CLI command and returns a deterministic POSIX exit code (`0`, `1`, `2`, `3`).
#[expect(
    clippy::too_many_lines,
    reason = "top-level subcommand dispatch table for all 6 CLI modes"
)]
pub fn run_cli(cli: Cli) -> ExitCode {
    init_stderr_tracing();

    let json_mode = cli.json || cli.output == CliOutputMode::Json;
    let ndjson_mode = cli.output == CliOutputMode::Ndjson;

    if matches!(cli.command, Command::Describe) {
        let mut out = std::io::stdout().lock();
        return match write_describe(&mut out) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => report_error(&err, json_mode),
        };
    }

    let sandbox = match SandboxEnv::open(&cli.brands_dir, &cli.assets_dir, &cli.output_dir) {
        Ok(sb) => sb,
        Err(err) => return report_error(&err, json_mode),
    };
    let engine = Arc::new(AppEngine::new(sandbox));

    match cli.command {
        Command::Mcp => {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(err) => {
                    return report_error(
                        &AppError::Internal {
                            detail: format!("failed to start tokio runtime: {err}"),
                        },
                        false,
                    );
                }
            };
            match rt.block_on(serve_stdio(engine)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => report_error(&err, false),
            }
        }
        Command::Presets => match engine.list_presets() {
            Ok(resp) => write_presets(&resp, json_mode),
            Err(err) => report_error(&err, json_mode),
        },
        Command::Generate {
            payload,
            brand,
            out,
            format,
            cta_text,
            size_px,
            module_style,
            frame,
            ecc,
            verify_profile,
            overwrite,
            dry_run,
            debug_overlay,
        } => {
            let brand_id = match BrandId::parse(&brand) {
                Ok(id) => id,
                Err(err) => return report_error(&AppError::Core(err), json_mode),
            };
            let output_basename = match SafeBasename::parse(&out) {
                Ok(b) => b,
                Err(err) => return report_error(&AppError::Core(err), json_mode),
            };
            let overrides = qr_core::spec::QrOverrides {
                cta_text,
                raster_size_px: size_px,
                module_style: module_style.map(Into::into),
                frame_template: frame.map(Into::into),
                ecc_level: ecc.map(Into::into),
                verify_profile: verify_profile.map(Into::into),
                ..qr_core::spec::QrOverrides::default()
            };
            let req = GenerateRequest {
                payload,
                brand_id,
                output_basename,
                formats: Some(format.into_iter().map(Into::into).collect()),
                overrides: Some(overrides),
                overwrite: Some(overwrite),
                dry_run: Some(dry_run),
                include_preview: Some(false),
                debug_overlay: Some(debug_overlay),
            };
            match engine.generate(&req) {
                Ok(resp) => write_generate(&resp, json_mode),
                Err(err) => report_error(&err, json_mode),
            }
        }
        Command::Verify { file, expected } => {
            let req = VerifyRequest {
                file_path: file,
                expected_payload: expected,
            };
            match engine.verify(&req) {
                Ok(resp) => write_verify(&resp, json_mode),
                Err(err) => report_error(&err, json_mode),
            }
        }
        Command::Batch {
            input,
            jobs,
            overwrite,
            dry_run,
        } => run_batch(
            &engine,
            &BatchOptions {
                input: &input,
                jobs,
                overwrite,
                dry_run,
                output_mode: if ndjson_mode {
                    CliOutputMode::Ndjson
                } else if json_mode {
                    CliOutputMode::Json
                } else {
                    CliOutputMode::Human
                },
            },
        ),
        Command::Describe => ExitCode::SUCCESS,
    }
}

fn init_stderr_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(filter)
        .json()
        .try_init();
}

fn write_json_line<W: Write, T: Serialize>(out: &mut W, value: &T) -> Result<(), AppError> {
    let s = serde_json::to_string(value).map_err(|err| AppError::Internal {
        detail: format!("JSON serialization error: {err}"),
    })?;
    writeln!(out, "{s}").map_err(|err| AppError::Internal {
        detail: format!("stdout write error: {err}"),
    })
}

fn write_presets(resp: &PresetsResponse, json_mode: bool) -> ExitCode {
    let mut out = std::io::stdout().lock();
    if json_mode {
        return match write_json_line(&mut out, resp) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => report_error(&err, true),
        };
    }
    let _ = writeln!(out, "Brands ({}):", resp.brands.len());
    for b in &resp.brands {
        let _ = writeln!(out, "  - {}: {}", b.id, b.description);
    }
    let _ = writeln!(out, "Logos: {}", resp.logos.join(", "));
    let _ = writeln!(out, "Fonts: {}", resp.fonts.join(", "));
    let _ = writeln!(out, "Frame templates: {}", resp.frame_templates.join(", "));
    ExitCode::SUCCESS
}

fn write_generate(resp: &GenerateResponse, json_mode: bool) -> ExitCode {
    let mut out = std::io::stdout().lock();
    if json_mode {
        return match write_json_line(&mut out, resp) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => report_error(&err, true),
        };
    }
    let _ = writeln!(
        out,
        "status={} dry_run={} v{} ({}x{}) ecc={:?} contrast={:.2}:1 logo={:.1}% duration={}ms",
        resp.status,
        resp.dry_run,
        resp.metrics.qr_version,
        resp.metrics.matrix_size,
        resp.metrics.matrix_size,
        resp.metrics.ecc_level,
        resp.metrics.min_contrast_ratio,
        resp.metrics.logo_area_ratio * 100.0,
        resp.metrics.duration_ms
    );
    for (fmt, path) in &resp.outputs {
        let _ = writeln!(out, "  [{fmt}] {path}");
    }
    ExitCode::SUCCESS
}

fn write_verify(resp: &VerifyResponse, json_mode: bool) -> ExitCode {
    let mut out = std::io::stdout().lock();
    if json_mode {
        let write_ok = write_json_line(&mut out, resp);
        if let Err(err) = write_ok {
            return report_error(&err, true);
        }
    } else {
        let _ = writeln!(
            out,
            "file={} decoded={} matches={:?} rqrr={} rxing={} size={}x{}",
            resp.file_path,
            resp.report.decoded,
            resp.report.matches_expected,
            resp.report.rqrr_decoded,
            resp.report.rxing_decoded,
            resp.report.width_px,
            resp.report.height_px
        );
    }
    if !resp.report.decoded || resp.report.matches_expected == Some(false) {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn write_describe<W: Write>(out: &mut W) -> Result<(), AppError> {
    let doc = serde_json::json!({
        "schema_version": "v1",
        "name": "qr-forge",
        "version": env!("CARGO_PKG_VERSION"),
        "exit_codes": {
            "0": "success",
            "1": "domain_or_operational_error",
            "2": "cli_usage_error",
            "3": "batch_partial_success"
        },
        "commands": ["presets", "generate", "verify", "batch", "describe", "mcp"],
        "mcp_tools": [
            {
                "name": "qr_list_presets",
                "inputSchema": draft2020_schema_map::<ListPresetsInput>(),
                "outputSchema": draft2020_schema_map::<PresetsResponse>()
            },
            {
                "name": "qr_generate",
                "inputSchema": draft2020_schema_map::<GenerateRequest>(),
                "outputSchema": draft2020_schema_map::<GenerateResponse>()
            },
            {
                "name": "qr_verify",
                "inputSchema": draft2020_schema_map::<VerifyRequest>(),
                "outputSchema": draft2020_schema_map::<VerifyResponse>()
            }
        ]
    });
    write_json_line(out, &doc)
}

struct BatchOptions<'a> {
    input: &'a PathBuf,
    jobs: Option<usize>,
    overwrite: bool,
    dry_run: bool,
    output_mode: CliOutputMode,
}

#[expect(
    clippy::too_many_lines,
    reason = "batch runner coordinates input loading, parallel execution, and exit code 0/1/3"
)]
fn run_batch(engine: &Arc<AppEngine>, opts: &BatchOptions<'_>) -> ExitCode {
    let input = opts.input;
    let jobs = opts.jobs;
    let overwrite = opts.overwrite;
    let dry_run = opts.dry_run;
    let json_mode = opts.output_mode == CliOutputMode::Json;
    let ndjson_mode = opts.output_mode == CliOutputMode::Ndjson;
    let lines: Vec<(usize, String)> = if input.as_os_str() == "-" {
        std::io::stdin()
            .lock()
            .lines()
            .enumerate()
            .filter_map(|(idx, line)| {
                let s = line.ok()?;
                let t = s.trim().to_owned();
                if t.is_empty() {
                    None
                } else {
                    Some((idx + 1, t))
                }
            })
            .collect()
    } else {
        match std::fs::read_to_string(input) {
            Ok(content) => content
                .lines()
                .enumerate()
                .filter_map(|(idx, line)| {
                    let t = line.trim().to_owned();
                    if t.is_empty() {
                        None
                    } else {
                        Some((idx + 1, t))
                    }
                })
                .collect(),
            Err(err) => {
                return report_error(
                    &AppError::Internal {
                        detail: format!("failed to read batch input file: {err}"),
                    },
                    json_mode || ndjson_mode,
                );
            }
        }
    };

    let process_line = |(lineno, raw): &(usize, String)| -> BatchRecord {
        match serde_json::from_str::<GenerateRequest>(raw) {
            Ok(mut req) => {
                if overwrite {
                    req.overwrite = Some(true);
                }
                if dry_run {
                    req.dry_run = Some(true);
                }
                match engine.generate(&req) {
                    Ok(res) => BatchRecord {
                        line: *lineno,
                        status: "ok".to_owned(),
                        result: Some(res),
                        error: None,
                    },
                    Err(err) => BatchRecord {
                        line: *lineno,
                        status: "error".to_owned(),
                        result: None,
                        error: Some(err.to_envelope().error),
                    },
                }
            }
            Err(err) => BatchRecord {
                line: *lineno,
                status: "error".to_owned(),
                result: None,
                error: Some(crate::error::ErrorPayload {
                    code: "ERR_INVALID_CONFIG".to_owned(),
                    message: format!("invalid JSON on line {lineno}: {err}"),
                    remediation: vec![
                        "Provide one valid GenerateRequest JSON object per line.".to_owned(),
                    ],
                    retryable: true,
                }),
            },
        }
    };

    let records = execute_batch_records(&lines, jobs, process_line);
    let ok_count = records.iter().filter(|r| r.status == "ok").count();
    let fail_count = records.len().saturating_sub(ok_count);

    let mut out = std::io::stdout().lock();
    if ndjson_mode {
        for rec in &records {
            let _ = write_json_line(&mut out, rec);
        }
    } else if json_mode {
        let summary = serde_json::json!({
            "status": if fail_count == 0 { "ok" } else if ok_count == 0 { "error" } else { "partial" },
            "total": records.len(),
            "succeeded": ok_count,
            "failed": fail_count,
            "records": records
        });
        let _ = write_json_line(&mut out, &summary);
    } else {
        let _ = writeln!(
            out,
            "batch total={} succeeded={} failed={}",
            records.len(),
            ok_count,
            fail_count
        );
    }

    if fail_count == 0 {
        ExitCode::SUCCESS
    } else if ok_count > 0 {
        ExitCode::from(3)
    } else {
        ExitCode::from(1)
    }
}

#[cfg(feature = "batch-parallel")]
fn execute_batch_records<F>(
    lines: &[(usize, String)],
    jobs: Option<usize>,
    process_line: F,
) -> Vec<BatchRecord>
where
    F: Fn(&(usize, String)) -> BatchRecord + Sync + Send,
{
    use rayon::prelude::*;

    if let Some(num_threads) = jobs.filter(|&n| n > 0)
        && let Ok(pool) = rayon::ThreadPoolBuilder::new()
            .num_threads(num_threads)
            .build()
    {
        return pool.install(|| lines.par_iter().map(&process_line).collect());
    }
    lines.par_iter().map(process_line).collect()
}

#[cfg(not(feature = "batch-parallel"))]
fn execute_batch_records<F>(
    lines: &[(usize, String)],
    _jobs: Option<usize>,
    process_line: F,
) -> Vec<BatchRecord>
where
    F: Fn(&(usize, String)) -> BatchRecord,
{
    lines.iter().map(process_line).collect()
}

fn report_error(err: &AppError, json_mode: bool) -> ExitCode {
    if json_mode {
        let mut out = std::io::stdout().lock();
        let _ = write_json_line(&mut out, &err.to_envelope());
    } else {
        let mut err_out = std::io::stderr().lock();
        let _ = writeln!(err_out, "[{}] {}", err.code(), err);
        for step in err.remediation() {
            let _ = writeln!(err_out, "  remediation: {step}");
        }
    }
    ExitCode::from(1)
}
