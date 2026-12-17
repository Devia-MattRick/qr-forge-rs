//! Hardened MCP `stdio` server built on `rmcp 3.15` (protocol `2026-07-28` + `2025-11-25` dual-era).
//!
//! Guarantees:
//! - Pure `stdout` reserved exclusively for JSON-RPC 2.0 framing (`tracing` routed to `stderr`).
//! - All CPU-bound rendering/verification dispatched via `tokio::task::spawn_blocking` + `Semaphore`.
//! - Centralized cancellation guard (`tokio::select! { biased; }`) on `context.ct`.
//! - Dual error semantics (SEP-1303): domain/guardrail errors return `Ok(CallToolResult::error(...))`.
//! - Draft 2020-12 `inputSchema` (`additionalProperties: false`) + `outputSchema` + `structuredContent` + `ToolAnnotations`.

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData as McpError, ServerHandler, ServiceExt as _, tool, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::error::AppError;
use crate::pipeline::{
    AppEngine, GenerateRequest, GenerateResponse, PresetsResponse, VerifyRequest, VerifyResponse,
};
use crate::sanitize_output::wrap_untrusted_qr_payload;

/// Empty closed input schema (`{"type":"object","additionalProperties":false}`) for `qr_list_presets`.
#[derive(Debug, Default, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListPresetsInput {}

/// Stateless MCP server wrapping [`AppEngine`] with bounded CPU concurrency.
#[derive(Clone)]
pub struct QrForgeMcpServer {
    engine: Arc<AppEngine>,
    cpu_permits: Arc<Semaphore>,
    tool_router: ToolRouter<Self>,
}

impl std::fmt::Debug for QrForgeMcpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QrForgeMcpServer").finish_non_exhaustive()
    }
}

#[tool_router]
impl QrForgeMcpServer {
    /// Creates a new `QrForgeMcpServer` bounded to `max_concurrency` parallel CPU tasks.
    pub fn new(engine: Arc<AppEngine>, max_concurrency: usize) -> Self {
        let permits = max_concurrency.max(1);
        Self {
            engine,
            cpu_permits: Arc::new(Semaphore::new(permits)),
            tool_router: Self::tool_router(),
        }
    }

    /// Lists available brand TOML profiles, logos, local fonts, and supported frame templates.
    #[tool(
        name = "qr_list_presets",
        description = "List available brand profiles (--brands-dir), approved logos (--assets-dir/logos), local fonts (--assets-dir/fonts), and decorative frame templates. Call this first to discover valid brand_id and logo_path values.",
        annotations(
            title = "List QR Brand Presets & Assets",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn qr_list_presets(
        &self,
        Parameters(_args): Parameters<ListPresetsInput>,
    ) -> Result<CallToolResult, McpError> {
        let engine = Arc::clone(&self.engine);
        let outcome =
            run_blocking_bounded(&self.cpu_permits, move || engine.list_presets()).await?;
        Ok(match outcome {
            Ok(resp) => build_structured_ok(&resp, None),
            Err(err) => build_domain_error(&err),
        })
    }

    /// Generates a branded, optically verified QR code (SVG/PNG/WebP) inside `--output-dir`.
    #[tool(
        name = "qr_generate",
        description = "Generate a deterministic, branded QR code and verify it with dual-engine optical decoding (rqrr + rxing at native, 256px, and 0.8px blur) before writing atomically to --output-dir. Fails safely with structured remediation if contrast < 4.5, logo > 0.22, path escapes sandbox, or file already exists (unless overwrite=true).",
        annotations(
            title = "Generate & Verify Branded QR Code",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn qr_generate(
        &self,
        Parameters(args): Parameters<GenerateRequest>,
    ) -> Result<CallToolResult, McpError> {
        let engine = Arc::clone(&self.engine);
        let include_preview = args.include_preview.unwrap_or(false);
        let outcome =
            run_blocking_bounded(&self.cpu_permits, move || engine.generate(&args)).await?;
        Ok(match outcome {
            Ok(resp) => {
                let preview_b64 = if include_preview {
                    resp.preview_png_base64.clone()
                } else {
                    None
                };
                build_structured_ok(&resp, preview_b64)
            }
            Err(err) => build_domain_error(&err),
        })
    }

    /// Audits an existing QR image/SVG inside `--output-dir` with dual-engine decoding.
    #[tool(
        name = "qr_verify",
        description = "Decode and audit an existing PNG, WebP, JPEG, or SVG QR artifact inside --output-dir using rqrr and rxing. Decoded text is treated as untrusted external data (OWASP MCP06).",
        annotations(
            title = "Verify Existing QR Artifact",
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn qr_verify(
        &self,
        Parameters(args): Parameters<VerifyRequest>,
    ) -> Result<CallToolResult, McpError> {
        let engine = Arc::clone(&self.engine);
        let outcome = run_blocking_bounded(&self.cpu_permits, move || engine.verify(&args)).await?;
        Ok(match outcome {
            Ok(resp) => build_verify_ok(&resp),
            Err(err) => build_domain_error(&err),
        })
    }
}

impl ServerHandler for QrForgeMcpServer {
    fn get_info(&self) -> ServerConfig {
        let mut cfg = ServerConfig::default();
        cfg.capabilities = ServerCapabilities::builder().enable_tools().build();
        cfg.instructions = Some(
            "qr-forge deterministic offline QR generator. Call qr_list_presets first to discover valid brand_id and asset paths, then qr_generate (returns compact metrics and relative paths; set overwrite=true only when intentionally replacing an existing file). On tool errors (isError=true), read `remediation` and retry with corrected parameters."
                .to_owned(),
        );
        cfg
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, McpError>> + Send + '_ {
        let mut tools = self.tool_router.list_all();
        // Attach Draft 2020-12 outputSchema and deterministic ordering (SEP-2549).
        for t in &mut tools {
            attach_output_schema(t);
        }
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        std::future::ready(Ok(ListToolsResult::with_all_items(tools)))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        let mut tool = self.tool_router.get(name).cloned()?;
        attach_output_schema(&mut tool);
        Some(tool)
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let tool_name = request.name.clone();
        let cancelled = context.ct.clone();

        // Centralized cancellation guard preventing orphaned handlers on notifications/cancelled.
        tokio::select! {
            biased;
            () = cancelled.cancelled() => Err(McpError::internal_error(
                format!("{tool_name} cancelled by client"),
                None,
            )),
            res = self.tool_router.call(ToolCallContext::new(self, request, context)) => res,
        }
    }
}

/// Starts the MCP server over `stdio` until EOF or cancellation.
pub async fn serve_stdio(engine: Arc<AppEngine>) -> Result<(), AppError> {
    let parallelism = std::thread::available_parallelism().map_or(4, std::num::NonZeroUsize::get);
    let server = QrForgeMcpServer::new(engine, parallelism);
    let transport = rmcp::transport::io::stdio();
    let running = server
        .serve(transport)
        .await
        .map_err(|err| AppError::Internal {
            detail: format!("failed to initialize MCP stdio transport: {err}"),
        })?;
    running.waiting().await.map_err(|err| AppError::Internal {
        detail: format!("MCP server loop terminated with error: {err}"),
    })?;
    Ok(())
}

async fn run_blocking_bounded<T, F>(
    semaphore: &Arc<Semaphore>,
    work: F,
) -> Result<Result<T, AppError>, McpError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    let _permit = Arc::clone(semaphore).acquire_owned().await.map_err(|err| {
        McpError::internal_error(format!("concurrency semaphore closed: {err}"), None)
    })?;

    tokio::task::spawn_blocking(work)
        .await
        .map_err(|err| McpError::internal_error(format!("worker task failed: {err}"), None))
}

fn build_structured_ok<T: Serialize>(
    value: &T,
    preview_png_base64: Option<String>,
) -> CallToolResult {
    let json_val = serde_json::to_value(value).unwrap_or(serde_json::Value::Null);
    let compact_text = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_owned());
    let mut content = vec![ContentBlock::text(compact_text)];
    if let Some(b64) = preview_png_base64 {
        content.push(ContentBlock::image(b64, "image/png"));
    }
    let mut res = CallToolResult::success(content);
    res.structured_content = Some(json_val);
    res
}

fn build_verify_ok(resp: &VerifyResponse) -> CallToolResult {
    let json_val = serde_json::to_value(resp).unwrap_or(serde_json::Value::Null);
    // OWASP MCP06: wrap untrusted decoded payload in provenance tags in TextContent.
    let mut text = format!(
        "file: {}\ndecoded: {}\nmatches_expected: {:?}\nrqrr: {}, rxing: {}, size: {}x{}\n",
        resp.file_path,
        resp.report.decoded,
        resp.report.matches_expected,
        resp.report.rqrr_decoded,
        resp.report.rxing_decoded,
        resp.report.width_px,
        resp.report.height_px
    );
    if let Some(payload) = &resp.report.payload {
        text.push_str(&wrap_untrusted_qr_payload(payload));
    }
    let mut res = CallToolResult::success(vec![ContentBlock::text(text)]);
    res.structured_content = Some(json_val);
    res
}

fn build_domain_error(err: &AppError) -> CallToolResult {
    let envelope = err.to_envelope();
    let json_val = serde_json::to_value(&envelope).unwrap_or(serde_json::Value::Null);
    let text = serde_json::to_string(&envelope).unwrap_or_else(|_| err.to_string());
    let mut res = CallToolResult::error(vec![ContentBlock::text(text)]);
    res.structured_content = Some(json_val);
    res
}

fn attach_output_schema(tool: &mut Tool) {
    let schema = match tool.name.as_ref() {
        "qr_list_presets" => draft2020_schema_map::<PresetsResponse>(),
        "qr_generate" => draft2020_schema_map::<GenerateResponse>(),
        "qr_verify" => draft2020_schema_map::<VerifyResponse>(),
        _ => None,
    };
    if let Some(map) = schema {
        tool.output_schema = Some(Arc::new(map));
    }
}

/// Generates a Draft 2020-12 JSON Schema object with inlined subschemas.
pub fn draft2020_schema_map<T: JsonSchema>() -> Option<serde_json::Map<String, serde_json::Value>> {
    let mut settings = schemars::generate::SchemaSettings::draft2020_12();
    settings.inline_subschemas = true;
    let generator = settings.into_generator();
    let root = generator.into_root_schema_for::<T>();
    serde_json::to_value(root)
        .ok()
        .and_then(|v| v.as_object().cloned())
}
