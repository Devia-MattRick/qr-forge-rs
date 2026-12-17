# `qr-forge`

> **Generador determinista, offline y de grado producción de códigos QR con branding corporativo, verificación óptica dual-engine en lazo cerrado y binario único dual CLI + servidor MCP (`stdio`).**

[![Rust 1.100.1](https://img.shields.io/badge/Rust-1.100.1%20%7C%20Edition%202024-orange.svg)](https://www.rust-lang.org/)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Zero Unsafe](https://img.shields.io/badge/unsafe__code-forbid-brightgreen.svg)](Cargo.toml)
[![MCP 2025/2026](https://img.shields.io/badge/MCP-rmcp%203.15%20%7C%20stdio-blueviolet.svg)](https://modelcontextprotocol.io/)

---

## 1. Propósito y Problemas que Resuelve

Generar códigos QR listos para producción y marca suele fallar por tres causas recurrentes:
1. **Dependencia de SaaS propietarios y acortadores** que secuestran los enlaces, cobran suscripciones recurrentes o rompen códigos impresos si el servicio cae.
2. **Degradación óptica en diseños estilizados o generados por IA**, donde logos sobredimensionados, gradientes de bajo contraste o módulos artísticos vuelven el QR ilegible en cámaras reales.
3. **Riesgos de seguridad y falta de determinismo** al automatizar desde agentes IA (rutas fuera de sandbox, SVG maliciosos con `<script>`, fuentes distintas por sistema operativo o *prompt injection* al leer QRs externos).

**`qr-forge` resuelve esto de raíz** con un único binario Rust (`~9.7 MiB`, 0 dependencias externas en runtime, 100 % offline) que combina:
- **Determinismo bit a bit:** Mismos inputs + mismo perfil TOML = exactamente el mismo SVG (fuente OFL `Inter-SemiBold.ttf` embebida vía `include_bytes!`; nunca carga fuentes del SO).
- **Verificación óptica obligatoria en tiempo de compilación (Typestate `VerifiedArtifacts`):** Ningún artefacto puede escribirse a disco sin superar decodificación dual-engine (`rqrr` + `rxing`) en resolución nativa (`1024 px`), *downscale* (`256 px`) y pruebas de estrés óptico.
- **Seguridad por diseño:** Sandbox *capability-based* (`cap-std`), escritura atómica **2PC Staging** (`tempfile` + `sync_all` + `persist_noclobber`), cortafuegos `AssetSanitizer` para logos y mitigación **OWASP MCP06** en lectura de QRs no confiables.

---

## 2. Alcance del Producto

### Disponible en `v1.0.0`
- **Codificación ISO/IEC 18004:** Versiones 1–40, niveles de corrección de errores `L` / `M` / `Q` / `H` y validación WCAG 2.1 (`>= 4.5:1` estricto, alerta debajo de `7.0:1`).
- **Políticas de payload:** `https:` por defecto; soporte explícito *opt-in* para `mailto:`, `tel:` y texto plano. Bloqueo de esquemas peligrosos (`javascript:`, `data:`, `file:`).
- **Arquitectura SVG-First de Doble Emisión (`VectorScene`):**
  - SVG estático (`to_static_svg()`) para rasterizado y verificación óptica.
  - SVG interactivo (`to_interactive_svg()`) con `<a href="..." target="_blank" rel="noopener noreferrer">` escapado en XML.
- **Personalización determinista:**
  - 4 estilos de módulo: `square`, `dots`, `rounded`, `fluid`.
  - 3 estilos de ojo externo (`square`, `circle`, `rounded`) y 3 internos (`square`, `dot`, `diamond`), colores independientes y `<linearGradient>`.
  - Incrustación de logos (`.svg`, `.png`, `.webp`, `.jpg`) con *knockout* alineado a grilla, forzado automático de `ECC = H` y auto-escalado de versión (`v >= 4`).
  - 4 plantillas de marco: `none`, `minimal-border`, `card-bottom-cta`, `badge-top-cta`.
- **Perfiles declarativos (`brands/*.toml`):** Sin recompilar el binario. Incluye perfiles listos (`default`, `acme-corporate`, `deviacrm`, `whatsapp-emerald`, `executive-dots`) y overrides granulares.
- **Exportación multi-formato:** `.svg`, `.png` y `.webp`, más modo `--debug-overlay`.
- **CLI completa + Batch paralelo:** `presets`, `generate`, `verify`, `batch` (paralelo con `rayon`, entrada JSONL / salida NDJSON), `describe` (esquemas Draft 2020-12) y `mcp`.
- **Servidor MCP `stdio` nativo:** 3 herramientas (`qr_list_presets`, `qr_generate`, `qr_verify`) con `inputSchema` / `outputSchema`, `structuredContent`, `ToolAnnotations` y ejecución asíncrona segura (`spawn_blocking` + semáforo).

### Roadmap (`v1.1+`)
- `preview-bundle/v1 --watch` para iteración visual en vivo.
- Transporte MCP **Streamable HTTP** (*Stateless-First* + OAuth 2.1 Resource Server + `ArtifactStore` S3).
- Target WebAssembly (`wasm32-unknown-unknown`; `qr-core` ya es 100 % libre de I/O).

---

## 3. Arquitectura y Stack Tecnológico

El workspace sigue un diseño modular de 4 crates con separación estricta de responsabilidades y reglas de ingeniería inmutables (`AGENTS.md`):

```text
qr-forge-rs/
├── crates/
│   ├── qr-core/      # 0 I/O: ISO/IEC 18004, WCAG 2.1, UrlPolicy, AnnotatedMatrix, knockout, ValidatedSpec
│   ├── qr-render/    # VectorScene dual, AssetSanitizer, FontRegistry (Inter embebida), resvg / tiny-skia
│   ├── qr-verify/    # Verificación óptica dual-engine (rqrr + rxing) y typestate VerifiedArtifacts
│   └── qr-app/       # Binario `qr-forge`: sandbox cap-std, escritura 2PC, CLI clap, batch rayon, MCP rmcp
├── brands/           # Perfiles declarativos de marca (*.toml)
├── assets/           # Logos aprobados (assets/logos/) y tipografía OFL (assets/fonts/Inter-SemiBold.ttf)
├── scripts/          # audit_gate.py (Quality Gate consolidado de 7 compuertas)
├── tests/            # Plan de pruebas y evidencia de verificación
└── .agents/skills/   # Skill operativa para agentes IA (`qr-forge`)
```

### Stack Principal
| Capa | Tecnología / Crate | Rol |
| :--- | :--- | :--- |
| **Lenguaje & Toolchain** | Rust `1.100.1`, Edition `2024`, `resolver = "3"`, MSRV `1.95` | Seguridad de memoria, `#![forbid(unsafe_code)]`, cero `.unwrap()` en producción |
| **Renderizado Vectorial / Raster** | `resvg`, `usvg`, `tiny-skia`, `image`, `webp` | Pipeline SVG-First, rasterizado determinista y exportación PNG/WebP |
| **Verificación Óptica** | `rqrr 0.11` + `rxing 0.9` | Validación dual-engine (nativo 1024 px, 256 px, desenfoque gaussiano / estrés de contraste) |
| **Seguridad & I/O** | `cap-std`, `tempfile`, `quick_cache` | Sandbox *capability-based*, escritura atómica 2PC, caché de assets sanitizados |
| **CLI & Concurrencia** | `clap`, `rayon`, `tokio`, `tracing` | Interfaz estructurada (`--json` / NDJSON), batch paralelo, logs exclusivos por `stderr` |
| **Protocolo MCP** | `rmcp 3.15`, `schemars` (Draft 2020-12) | Servidor MCP `stdio` tipado con `structuredContent` y protección OWASP MCP06 |

---

## 4. Metodologías y Garantías de Ingeniería

- **Typestate de Verificación (`VerifiedArtifacts`):** El constructor de `VerifiedArtifacts` es privado dentro de `qr-verify`. El compilador impide que `qr-app` persista un QR que no haya pasado la compuerta óptica.
- **Autocorrección en 1 Turno para Agentes:** Todo error de dominio devuelve un sobre JSON uniforme (`error.code`, `error.message`, `error.remediation[]`, `error.retryable`) con códigos de salida deterministas (`0` éxito, `1` error de dominio/óptico, `2` uso CLI, `3` éxito parcial en `batch`).
- **Quality Gate de 7 Compuertas (`scripts/audit_gate.py`):** Valida `cargo fmt`, `cargo doc`, `cargo clippy` (pedantic + `unwrap_used`/`expect_used`/`print_stdout` en `deny`), suite de tests, `cargo deny` (licencias y advisories en `deny.toml`) y escaneo estático de seguridad.

---

## 5. Inicio Rápido

### Compilación
```bash
cargo build --release --locked
```

### Uso por CLI
```bash
# 1. Listar perfiles de marca, logos y plantillas disponibles
./target/release/qr-forge --brands-dir brands --assets-dir assets --output-dir out presets --json

# 2. Generar un QR verificado en SVG, PNG y WebP
./target/release/qr-forge --brands-dir brands --assets-dir assets --output-dir out generate \
  --payload "https://deviacrm.com/" \
  --brand deviacrm \
  --out mi-qr \
  --format svg,png,webp \
  --cta-text "CONOCE DEVIACRM" \
  --json

# 3. Auditar cualquier archivo QR existente
./target/release/qr-forge --brands-dir brands --assets-dir assets --output-dir out verify \
  --file mi-qr.png \
  --expected "https://deviacrm.com/" \
  --json

# 4. Generación masiva paralela desde JSONL (emite NDJSON por stdout)
./target/release/qr-forge --brands-dir brands --assets-dir assets --output-dir out \
  --output ndjson batch --input lote.jsonl --jobs 8
```

### Integración como Servidor MCP (`stdio`)
Agrega el binario a la configuración `mcpServers` de tu cliente MCP:

```json
{
  "mcpServers": {
    "qr-forge": {
      "command": "/ruta/a/target/release/qr-forge",
      "args": [
        "--brands-dir", "/ruta/a/brands",
        "--assets-dir", "/ruta/a/assets",
        "--output-dir", "/ruta/a/out",
        "mcp"
      ]
    }
  }
}
```

Herramientas expuestas:
- `qr_list_presets`: Descubre perfiles `brands/*.toml`, logos, fuentes y plantillas.
- `qr_generate`: Ejecuta el pipeline completo de 5 etapas y escribe atómicamente solo si pasa verificación óptica (`overwrite: false` por defecto, soporta `dry_run: true`).
- `qr_verify`: Decodifica y audita archivos `.png`, `.webp`, `.jpg` o `.svg` con envoltura anti-*prompt-injection* (`OWASP MCP06`).

---

## 6. Verificación y Calidad

```bash
python scripts/audit_gate.py
```

---

## 7. Licencia

Licenciado bajo **MIT** o **Apache-2.0**, a tu elección. Ver [LICENSE-MIT](LICENSE-MIT).
