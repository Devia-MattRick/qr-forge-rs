# Contratos MCP, Esquemas JSON y Plantilla `brands/*.toml`

## 1. Contratos de las 3 Herramientas MCP (`Draft 2020-12`)

Todas las herramientas declaran `additionalProperties: false` en `inputSchema`, publican `outputSchema`, devuelven `structuredContent` + `TextContent` compacto y declaran `ToolAnnotations`.

### 1.1 `qr_list_presets`
- **Annotations:** `readOnlyHint: true`, `idempotentHint: true`, `destructiveHint: false`, `openWorldHint: false`.
- **Input:** `{}`
- **Output (`structuredContent`):**
  ```json
  {
    "brands": [
      {
        "id": "acme-corporate",
        "description": "White card with rounded modules, corporate blue gradient, center logo, and bottom CTA",
        "frame_template": "card-bottom-cta",
        "logo_enabled": true
      }
    ],
    "logos": ["logos/acme-mark.png", "logos/acme-mark.svg"],
    "fonts": ["fonts/Inter-SemiBold.ttf"],
    "frame_templates": ["none", "minimal-border", "card-bottom-cta", "badge-top-cta"]
  }
  ```

### 1.2 `qr_generate`
- **Annotations:** `readOnlyHint: false`, `idempotentHint: true`, `destructiveHint: false`, `openWorldHint: false`.
- **Input:**
  ```json
  {
    "payload": "https://example.com/campaign",
    "brand_id": "acme-corporate",
    "output_basename": "campaign-q2",
    "formats": ["svg", "png", "webp"],
    "overrides": {
      "cta_text": "VER CATÁLOGO",
      "embed_hyperlink": true,
      "raster_size_px": 1024,
      "logo_path": "logos/acme-mark.svg",
      "logo_max_area_ratio": 0.15,
      "ecc_level": "H",
      "module_style": "rounded",
      "foreground": "#0F172A",
      "background": "#FFFFFF",
      "frame_template": "card-bottom-cta",
      "verify_profile": "strict",
      "payload_policy": "https_only"
    },
    "overwrite": false,
    "dry_run": false,
    "include_preview": false,
    "debug_overlay": false
  }
  ```
  *Nota:* Todos los campos de `overrides` son opcionales (`Option<T>`); omitir un campo preserva el valor definido en `brands/<brand_id>.toml`. Pasar `"logo_path": ""` desactiva el logo del perfil.
- **Output Exitoso (`structuredContent`):**
  ```json
  {
    "status": "ok",
    "dry_run": false,
    "outputs": {
      "svg": "campaign-q2.svg",
      "png": "campaign-q2.png"
    },
    "metrics": {
      "payload": "https://example.com/campaign",
      "qr_version": 4,
      "matrix_size": 33,
      "ecc_level": "H",
      "logo_area_ratio": 0.1111,
      "min_contrast_ratio": 5.17,
      "verified_native": true,
      "verified_downscaled_256px": true,
      "verified_stress": true,
      "duration_ms": 165
    },
    "warnings": []
  }
  ```

### 1.3 `qr_verify`
- **Annotations:** `readOnlyHint: true`, `idempotentHint: true`, `destructiveHint: false`, `openWorldHint: false`.
- **Input:**
  ```json
  {
    "file_path": "campaign-q2.png",
    "expected_payload": "https://example.com/campaign"
  }
  ```
- **Output (`structuredContent`):**
  ```json
  {
    "status": "ok",
    "file_path": "campaign-q2.png",
    "report": {
      "decoded": true,
      "payload": "https://example.com/campaign",
      "matches_expected": true,
      "rqrr_decoded": true,
      "rxing_decoded": true,
      "width_px": 1024,
      "height_px": 1204,
      "luma_dynamic_range": 0.94
    }
  }
  ```

### 1.4 Sobre de Error Uniforme (CLI `--json` y MCP `CallToolResult::error`)
```json
{
  "error": {
    "code": "ERR_LOW_CONTRAST",
    "message": "insufficient optical contrast (1.61:1, minimum required 4.50:1): ...",
    "remediation": [
      "Darken `foreground` (and `foreground_gradient_end` if set) or lighten `background` to reach contrast >= 7.0:1 (hard minimum 4.5:1).",
      "Ensure background luminance is greater than foreground luminance unless `allow_inverted = true`."
    ],
    "retryable": true
  }
}
```

---

## 2. Esquema Declarativo de Perfil de Marca (`brands/*.toml`)

Todos los structs usan `#[serde(deny_unknown_fields)]` (claves desconocidas producen `ERR_INVALID_CONFIG`).

```toml
[meta]
id = "mi-marca"                         # ^[a-zA-Z0-9][a-zA-Z0-9._-]{0,127}$
description = "Descripción del perfil"

[palette]
foreground = "#0F172A"                  # #RRGGBB
foreground_gradient_end = "#1D4ED8"     # Opcional
gradient_angle_deg = 45.0
background = "#FFFFFF"
eye_outer_color = "#0F172A"             # Opcional (hereda foreground)
eye_inner_color = "#2563EB"             # Opcional (hereda foreground)
allow_inverted = false                  # true permite claro sobre oscuro

[geometry]
module_style = "rounded"                # square | dots | rounded | fluid
module_radius_ratio = 0.35              # 0.0..=0.5 (usado en rounded)
eye_outer_style = "rounded"             # square | circle | rounded
eye_inner_style = "dot"                 # square | dot | diamond
quiet_zone_modules = 4                  # Mínimo obligatorio: 4
min_qr_version = 4                      # Opcional: 1..=40

[logo]
enabled = true
path = "logos/acme-mark.svg"            # Relativo a --assets-dir
max_area_ratio = 0.15                   # Recomendado <= 0.18; hard cap 0.22
padding_modules = 1
container_shape = "squircle"            # none | square | circle | squircle
container_bg = "#FFFFFF"

[frame]
template = "card-bottom-cta"            # none | minimal-border | card-bottom-cta | badge-top-cta
border_color = "#E2E8F0"
cta_bg_color = "#0F172A"
cta_text_color = "#FFFFFF"
font_path = "fonts/Inter-SemiBold.ttf"  # Relativo a --assets-dir (fallback: Inter embebida)
default_cta = "ESCANEAR"                # Máx. 64 bytes, sin chars de control
corner_radius_px = 28
corner_badge_path = "logos/social/instagram.svg"  # Opcional: badge en esquina inferior derecha
corner_badge_shape = "circle"                     # none | square | circle | squircle (default: circle)
corner_badge_bg = "#FFFFFF"                       # Color de fondo del badge (default: #FFFFFF)
corner_badge_size_px = 128                        # 64..=180 px en lienzo 1024px (default: 128)

[output_defaults]
embed_hyperlink = true                  # Envuelve SVG interactivo en <a href="...">
raster_size_px = 1024                   # 256..=4096
```

---

## 3. Formato de Entrada para `qr-forge batch` (JSONL)

Cada línea es un objeto JSON `GenerateRequest` independiente:

```jsonl
{"payload":"https://example.com/item-1","brand_id":"default","output_basename":"item-1","formats":["svg","png"]}
{"payload":"https://example.com/item-2","brand_id":"acme-corporate","output_basename":"item-2","formats":["png","webp"],"overrides":{"cta_text":"VER FICHA"}}
```
