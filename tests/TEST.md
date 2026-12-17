# `qr-forge` — Plan de Pruebas y Evidencia (`TEST.md`)

## Parte 1: Plan de Pruebas (Escrito antes de la implementación)

### Capa 1 — Unitarias Deterministas y Property-Based (`qr-core`)
- Vectores WCAG 2.1 oficiales (blanco/negro `21.0`, gris `#767676`/`#FFFFFF` `>= 4.5`, rojo/blanco, degradados peor caso, polaridad invertida).
- `UrlPolicy`: aceptación de `https://`, opt-in `mailto:`/`tel:`/texto plano, rechazo de `javascript:`, `data:`, `file:`, chars de control.
- `SafeBasename` y `BrandId`: rechazo de `../`, `/abs`, `-flag`, `\0`, `\r`, `\n`.
- `AnnotatedMatrix`: conteo exacto de `Finder` (`147`), `Separator`, `Timing`, `Alignment`, `FormatInfo`, `VersionInfo` en versiones `1`, `2`, `7`, `40`.
- `proptest`: 200+ URLs aleatorias (10..500 chars) verificando cero colisiones de *knockout* con patrones estructurales, `quiet_zone >= 4` y coincidencia exacta de `logo_area_ratio`.

### Capa 2 — Snapshots Vectoriales y Doble Emisión (`qr-render`)
- `insta` snapshots para `square`, `dots`, `rounded`, `fluid` y las 4 plantillas de marco (`none`, `minimal-border`, `card-bottom-cta`, `badge-top-cta`).
- Paridad geométrica entre `to_static_svg()` (sin `<a>`) y `to_interactive_svg()` (con `<a href="..." target="_blank" rel="noopener noreferrer">` y escape XML estricto).
- Reproducibilidad determinista: dos ejecuciones idénticas producen el mismo SHA-256 del SVG.

### Capa 3 — Estrés Óptico Dual-Engine y Magic Bytes (`qr-verify` + `qr-render`)
- Matriz combinatoria: 4 estilos de módulo × 3 estilos de ojos × 4 plantillas de marco × logos SVG y PNG con alfa.
- Verificación dual (`rqrr` + `rxing`) en: (a) `1024px` nativo, (b) `256px` downscaled, (c) blur gaussiano `sigma = 0.8px`.
- Verificación de magic bytes reales (`\x89PNG\r\n\x1a\n`, `RIFF....WEBP`, `<svg`) y dimensiones exactas.

### Capa 4 — Seguridad Adversaria, CLI Subprocess y Contrato MCP (`qr-app`)
- Logos SVG hostiles (`<script>`, `onload=`, `<foreignObject>`, `https://`, entidades recursivas) y decompression bombs (`>4096×4096` / `>5 MiB`).
- Escape de sandbox (`../`, rutas absolutas, symlinks externos) bloqueado con `ERR_PATH_SANDBOX` sin filtrar `sandbox_root`.
- OWASP MCP06: payload de QR con `<|im_start|>` y Bidi override defangado y envuelto en `<untrusted_source_data>`.
- `tests/cli_subprocess.rs`: invocación real del binario sin `cwd` (`presets`, `describe`, `generate --dry-run`, `generate`, `ERR_FILE_EXISTS`, `--overwrite`, `verify`, `batch` código `0` y `3`) con `stdout` 100 % JSON válido.
- `tests/mcp_contract.rs`: sesión JSON-RPC 2.0 real sobre `stdio`, `tools/list` (`outputSchema`, `ToolAnnotations`, `additionalProperties: false`), ciclo error + autocorrección en 1 turno, `notifications/cancelled`, fuzzing JSON malformado y 0 contaminación en `stdout`.

---

## Parte 2: Resultados de Ejecución (100 % PASS)

**Fecha de verificación:** 2026-12-16  
**Toolchain:** `rustc 1.100.1` / `cargo 1.100.1` (`edition = "2024"`, `resolver = "3"`, MSRV `1.95`)

### Quality Gate Consolidado (`python scripts/audit_gate.py`)

```text
[PASS] cargo fmt --check
[PASS] cargo doc -D warnings
[PASS] cargo clippy (CARGO_BUILD_WARNINGS=deny)
[PASS] cargo test --workspace
[PASS] cargo test --doc
[PASS] cargo deny check
[PASS] static scan (unwrap/println-mcp/allow-reason)

Audit gate summary: 7/7 passed
```

### Cobertura de Suites Ejecutadas (100 % PASS)
- `qr-core` (10 tests: WCAG 2.1, `UrlPolicy`, `SafeBasename`, `AnnotatedMatrix` v1/v2/v7/v40, `knockout` + `proptest` 256 casos aleatorios).
- `qr-verify` (verificación dual-engine `rqrr 0.11` + `rxing 0.9` en `1024px`, `256px`, blur `0.8px`, magic bytes PNG/WebP y decodificación de SVG interactivo `<a href>`).
- `qr-app::sanitize_output` (defanging ZWSP + purga Bidi OWASP MCP06).
- `tests/optical_stress.rs` (matriz combinatoria 4 estilos × 4 marcos × logos SVG/PNG + magic bytes + reproducibilidad bit-a-bit SHA-256 + `--debug-overlay`).
- `tests/adversarial_security.rs` (logos SVG hostiles `<script>`/`onload`/`<foreignObject>`/`https://`/`<!ENTITY>`, decompression bombs `>5 MiB` y `8192×8192`, escape de sandbox sin fuga de `sandbox_root`).
- `tests/cli_subprocess.rs` (binario real sin `cwd`: `--help`, `describe --json`, `presets --json`, `generate --dry-run --json`, `generate --json`, `ERR_FILE_EXISTS`, `--overwrite`, `verify --json`, `batch --output ndjson` con exit code `3` parcial).
- `tests/mcp_contract.rs` (subproceso real `qr-forge mcp` sobre `stdio`: `initialize`, `tools/list` ordenado con `outputSchema` + `ToolAnnotations` + `additionalProperties: false`, `qr_list_presets`, ciclo de error `ERR_LOW_CONTRAST` + autocorrección en 1 turno, `qr_verify` con `<untrusted_source_data>`, bloqueo `ERR_PATH_SANDBOX`, 100 % pureza de `stdout`).

### Build Release y Latencia Real
- **Binario único:** `target/release/qr-forge.exe` (`10,168,320 bytes` / `9.70 MiB`, 0 dependencias dinámicas de Cairo/ImageMagick/OpenSSL, fuente OFL `Inter-SemiBold.ttf` embebida).
- **Latencia en frío (`acme-corporate`, logo SVG, tarjeta `1024×1204`, SVG+PNG+WebP + verificación dual-engine 3 pasadas):** **`165 ms`** (`< 200 ms` objetivo KPI del PRD).

