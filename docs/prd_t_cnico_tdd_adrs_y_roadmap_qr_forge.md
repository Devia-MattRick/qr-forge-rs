# Especificación Técnica Integral: `qr-forge`

**Generador Determinista de Códigos QR con Branding, Verificación Óptica y Soporte Nativo para Agentes IA (CLI + MCP)**

| Campo | Valor | 
| ----- | ----- | 
| **Proyecto** | `qr-forge` | 
| **Versión del Documento** | 1.0.0 | 
| **Estado** | Aprobado para implementación | 
| **Stack Principal** | Rust (100 % Pure Rust, cero dependencias C en tiempo de ejecución) | 
| **Interfaces** | Binario único dual: CLI (`clap`) + Servidor MCP (`stdio` / JSON-RPC 2.0) | 
| **Estándares de Referencia** | ISO/IEC 18004:2024, SVG 2, WCAG 2.1 (contraste), Model Context Protocol (MCP) | 

## Parte 1: PRD (Product Requirements Document)

### 1.1 Visión y Problema

Los generadores de códigos QR comerciales introducen dependencias críticas de terceros (acortadores propietarios, suscripciones, rastreo, expiración de enlaces) y los flujos visuales tradicionales dependen de edición manual o de modelos generativos de imagen que degradan la legibilidad óptica de la matriz QR.

**`qr-forge`** resuelve este problema proporcionando una herramienta **100 % autogestionada, sin conexión a internet y sin dependencias de terceros**, diseñada desde el inicio para ser operada por **Agentes IA** mediante MCP o línea de comandos. Combina estilizado de marca de alta calidad (geometría de módulos, ojos personalizados, incrustación de logotipos, marcos con CTA y tipografía propia) con una **puerta de verificación óptica en lazo cerrado** que garantiza que ningún archivo ilegible sea entregado.

### 1.2 Objetivos y Métricas de Éxito (KPIs)

* **Cero dependencias externas en runtime:** 0 llamadas HTTP, 0 librerías C/SO requeridas (sin Cairo, ImageMagick, librsvg ni navegadores headless).

* **Tasa de legibilidad verificada del 100 %:** Todo QR emitido exitosamente debe pasar la decodificación automática byte a byte tanto a resolución nativa como en versión reducida (*downscale* a $256\text{ px}$).

* **Latencia determinista:** Generación + incrustación de logo + rasterización + verificación en menos de $200\text{ ms}$ para una salida PNG de $1024 \times 1024\text{ px}$ en hardware estándar.

* **Auto-corrección por Agentes IA:** Al menos el $95\text{ \%}$ de configuraciones inválidas enviadas por un agente deben poder resolverse en un único reintento gracias a diagnósticos estructurados y sugerencias de remediación.

* **Reproducibilidad bit a bit:** Dos ejecuciones con los mismos inputs y perfil TOML deben producir salidas SVG idénticas.

### 1.3 Alcance

#### Dentro del alcance (*In-Scope*)

* Codificación de URLs (`https://`) y payloads de texto configurables bajo ISO/IEC 18004.

* Hipervínculo digital incrustado opcional vía elemento SVG 2 `<a href="...">`.

* Motor de estilizado vectorial: geometría de módulos (*square*, *dots*, *rounded*, *fluid*), ojos (*finder patterns*) personalizables, colores sólidos y degradados lineales.

* Incrustación segura de logotipos (`.svg`, `.png`, `.webp`, `.jpg`) con recorte limpio de módulos subyacentes (*module knockout*).

* Plantillas paramétricas de marco con texto CTA y carga de fuentes locales (`.ttf`/`.otf`).

* Perfiles declarativos de branding versionados en archivos `brands/*.toml`.

* Exportación a SVG vectorial, PNG y WebP.

* Verificación óptica automatizada en lazo cerrado.

* Interfaz dual: CLI determinista y servidor MCP con 3 herramientas core.

#### Fuera del alcance (*Out-of-Scope*)

* Generación o retoque de píxeles del código QR mediante modelos de IA generativa (difusión/imagen). La preparación de assets externos se realiza en un paso previo desacoplado.

* Servicio SaaS de redirección dinámica o analíticas web (si se desean enlaces dinámicos, el QR codificará una ruta bajo un subdominio propio del usuario con HTTP `302`/`307`).

* Interfaz gráfica de escritorio (GUI) o servidor web público multi-tenant.

* Códigos de barras 1D o Micro QR en v1.0.

### 1.4 Actores y Flujos de Uso

1. **Agente IA (vía MCP):** Consulta los presets disponibles (`qr_list_presets`), solicita la generación con un perfil de marca y overrides acotados (`qr_generate`), lee diagnósticos si falla algún guardrail y audita archivos existentes (`qr_verify`).

2. **Pipeline CI/CD o Automatización (vía CLI):** Invoca `qr-forge generate` con flags deterministas y códigos de salida POSIX para generar assets en tiempo de compilación o despliegue.

3. **Propietario / Diseñador de Marca:** Define y versiona paletas, fuentes, logotipos y plantillas en `brands/*.toml` dentro del repositorio.

### 1.5 Requisitos Funcionales (RF)

| ID | Requisito | Prioridad | Criterio de Aceptación | 
| ----- | ----- | ----- | ----- | 
| **RF-01** | **Codificación ISO/IEC 18004** | P0 | Genera matrices válidas versiones 1 a 40 con niveles ECC `L`, `M`, `Q`, `H` usando `qrcodegen`. | 
| **RF-02** | **Validación estricta de URLs** | P0 | Solo permite esquema `https:` por defecto (configurable explícitamente para `mailto:`, `tel:` o texto plano); bloquea `javascript:`, `data:` y `file:`. | 
| **RF-03** | **Hipervínculo SVG 2 incrustado** | P0 | Cuando `embed_hyperlink = true`, envuelve el contenido en `<a href="..." target="_blank" rel="noopener noreferrer">` con escape XML estricto. | 
| **RF-04** | **Estilizado de módulos y ojos** | P0 | Clasifica cada coordenada de la matriz para renderizar ojos y módulos de datos con estilos y colores independientes. | 
| **RF-05** | **Incrustación de logos con *knockout*** | P0 | Recorta módulos de datos bajo el bounding box del logo + halo sin tocar patrones estructurales; fuerza `ECC = H` automáticamente. | 
| **RF-06** | **Marcos de branding y tipografía** | P1 | Soporta al menos 4 plantillas (`none`, `minimal-border`, `card-bottom-cta`, `badge-top-cta`) con fuentes locales vía `fontdb`. | 
| **RF-07** | **Perfiles de marca declarativos** | P0 | Carga configuración desde `brands/*.toml` y permite sobrescribir parámetros específicos en tiempo de llamada. | 
| **RF-08** | **Exportación multiformato** | P0 | Genera `.svg` (fuente de verdad) y rasteriza opcionalmente a `.png` y `.webp` a resolución configurable (`size_px`). | 
| **RF-09** | **Verificación en lazo cerrado** | P0 | Rasteriza en memoria y decodifica con `rqrr` (escala nativa + $256\text{ px}$); bloquea la entrega si el payload decodificado difiere del original. | 
| **RF-10** | **Interfaz Dual CLI + MCP** | P0 | Un único binario expone subcomandos CLI (`generate`, `verify`, `presets`) y modo servidor `qr-forge mcp` sobre `stdio`. | 

### 1.6 Requisitos No Funcionales (RNF)

* **RNF-01 (Seguridad de I/O y Sandbox):** El servidor MCP solo puede leer logos/fuentes dentro de directorios permitidos (`--assets-dir`, `--brands-dir`) y solo puede escribir resultados dentro de `--output-dir`, previniendo *path traversal* (`../` y enlaces simbólicos escapando del sandbox).

* **RNF-02 (Seguridad de SVG):** Los logos SVG de entrada deben ser saneados/parseados mediante `usvg` sin resolución de recursos externos, descartando `<script>`, manejadores `on*`, `<foreignObject>` y referencias HTTP/file.

* **RNF-03 (Protocolo MCP limpio):** En modo `mcp`, `stdout` queda reservado exclusivamente para mensajes JSON-RPC 2.0; todo log o diagnóstico interno debe emitirse por `stderr`.

* **RNF-04 (Eficiencia de tokens para Agentes):** Las respuestas MCP devuelven rutas de archivo y métricas compactas; nunca embeben binarios Base64 salvo que el agente solicite explícitamente `include_preview: true`.

* **RNF-05 (Portabilidad):** Compilación estática sencilla en Linux (`x86_64`/`aarch64`), macOS (Apple Silicon) y Windows con `cargo build --release`.

## Parte 2: TDD (Technical Design Document & Estrategia Test-Driven)

### 2.1 Arquitectura del Sistema

#### Pipeline Determinista de 5 Etapas

```
  [ Agente IA (MCP) / Usuario (CLI) ]
                   │
                   ▼
  ┌────────────────────────────────────────────────────────┐
  │ Etapa 1: Validación, Sandbox y Resolución de Perfil    │
  │  • Parsing URL (WHATWG)  • Merge TOML + overrides      │
  │  • Contraste WCAG 2.1    • Validación de rutas sandbox │
  └────────────────────────┬───────────────────────────────┘
                           ▼
  ┌────────────────────────────────────────────────────────┐
  │ Etapa 2: Codificación y Clasificación Semántica        │
  │  • qrcodegen (ISO/IEC 18004)  • Auto-bump versión QR   │
  │  • Mapa de roles: Finder, Alignment, Timing, Format,   │
  │    Version, Data  • Cálculo seguro de zona knockout    │
  └────────────────────────┬───────────────────────────────┘
                           ▼
  ┌────────────────────────────────────────────────────────┐
  │ Etapa 3: Motor Vectorial SVG (Fuente de Verdad)        │
  │  • Trazado <path> estilizado  • Ojos personalizados    │
  │  • Incrustación logo (SVG saneado / PNG Base64)        │
  │  • Marco paramétrico + CTA    • <a href> opcional      │
  └────────────────────────┬───────────────────────────────┘
                           ▼
  ┌────────────────────────────────────────────────────────┐
  │ Etapa 4: Rasterización Determinista en Memoria         │
  │  • usvg + fontdb (fuentes locales, sin red)            │
  │  • resvg + tiny-skia -> Pixmap RGBA                    │
  │  • Codificación opcional PNG / WebP                    │
  └────────────────────────┬───────────────────────────────┘
                           ▼
  ┌────────────────────────────────────────────────────────┐
  │ Etapa 5: Puerta de Verificación en Lazo Cerrado        │
  │  • rqrr sobre imagen nativa (ej. 1024px)               │
  │  • rqrr sobre downscale simulado (256px)               │
  │  • Aserción exacta: decoded == payload                 │
  └────────────────────────┬───────────────────────────────┘
                           │
             ┌─────────────┴─────────────┐
             ▼ (PASS)                    ▼ (FAIL)
   Escribe archivos en sandbox   No escribe salida final
   Retorna JSON métricas + path  Retorna JSON diagnóstico + remediation


```

#### Estructura del Cargo Workspace

```
qr-forge/
├── Cargo.toml                  # Workspace + dependencias compartidas
├── Cargo.lock                  # Reproducibilidad exacta
├── brands/                     # Perfiles declarativos (*.toml)
│   └── default.toml
├── assets/
│   ├── logos/                  # SVGs y PNGs aprobados
│   └── fonts/                  # Fuentes .ttf/.otf locales
├── tests/                      # Fixtures, snapshots y suites end-to-end
└── crates/
    ├── qr-core/                # 0 I/O: matriz, roles, URLs, contraste, modelos
    ├── qr-render/              # Generación SVG + rasterización resvg/tiny-skia + image
    ├── qr-verify/              # Decodificación rqrr + estrés óptico
    └── qr-app/                 # Binario único: CLI (clap) + MCP (rmcp) + Sandbox


```

### 2.2 Responsabilidad por Crate y Dependencias

| Crate Interno | Responsabilidad | Dependencias Externas Clave | 
| ----- | ----- | ----- | 
| `qr-core` | Lógica matemática pura y reglas de negocio. Sin acceso a disco ni red. | `qrcodegen`, `url`, `serde`, `schemars`, `thiserror` | 
| `qr-render` | Construcción de SVG tipado, procesamiento de logos raster/SVG, plantillas de marco y rasterización. | `resvg`, `usvg`, `tiny-skia`, `fontdb`, `image`, `base64` | 
| `qr-verify` | Conversión a escala de grises, *downscaling* y verificación óptica con diagnóstico detallado. | `rqrr`, `image` | 
| `qr-app` | Punto de entrada único, carga de TOML, sandbox de rutas, subcomandos CLI y servidor MCP. | `clap`, `rmcp`, `tokio`, `toml`, `serde_json`, `tracing` | 

### 2.3 Invariantes Matemáticas y Guardrails Ópticos

Todas las reglas ópticas viven en `qr-core` y se evalúan antes y después del renderizado:

1. **Dimensión de la matriz y Zona de Silencio (*Quiet Zone*):**
   Para una versión QR $v \in \{1, \dots, 40\}$, el número de módulos por lado es:

   $$
   N(v) = 21 + 4(v - 1)
   $$

   Con un margen blanco obligatorio $Q \ge 4$ módulos por lado, el tamaño lógico del área QR (antes del marco decorativo) es:

   $$
   S = N(v) + 2Q
   $$

2. **Techo de oclusión por logotipo (*Module Knockout*):**
   Sea $A_{\text{knockout}} = w_k \times h_k$ el área en módulos cuadrados suprimidos para alojar el logo y su halo de margen (*padding*). Cuando existe un logo:

   * El nivel de corrección de errores se fija obligatoriamente en `Ecc::High` (tolerancia teórica máxima del $30\text{ \%}$ de *codewords*).

   * La razón de área ocluida debe satisfacer:

     $$
     R_{\text{logo}} = \frac{w_k \times h_k}{N(v)^2} \le R_{\max}
     $$

     donde el valor recomendado es $R_{\max} = 0.18$ y el techo estricto inviolable (*hard cap*) es $0.22$.

   * **Regla de no-intersección estructural:** Para toda coordenada $(x, y)$ dentro de la caja de *knockout*, su rol semántico debe ser exclusivamente `ModuleRole::Data` o `ModuleRole::Empty`. Jamás puede intersectar `Finder`, `Separator`, `Timing` o `FormatInfo`. Si $N(v)$ es demasiado pequeño para alojar el logo sin colisionar (típicamente $v \le 3$), el motor eleva automáticamente la versión mínima a $v_{\min} \ge 4$.

3. **Contraste óptico (Luminancia Relativa WCAG 2.1):**
   Para cada canal normalizado $c \in \{R, G, B\} \subset [0, 1]$ en espacio sRGB, la componente linealizada es:

   $$
   c_{\text{lin}} = \begin{cases} \frac{c}{12.92} & \text{si } c \le 0.04045 \\ \left(\frac{c + 0.055}{1.055}\right)^{2.4} & \text{si } c > 0.04045 \end{cases}
   $$

   La luminancia relativa resulta:

   $$
   L = 0.2126 R_{\text{lin}} + 0.7152 G_{\text{lin}} + 0.0722 B_{\text{lin}}
   $$

   El ratio de contraste entre la luminancia mayor $L_1$ y la menor $L_2$ se calcula como:

   $$
   C = \frac{L_1 + 0.05}{L_2 + 0.05}
   $$

   * **Bloqueo duro (*Error*):** $C < 4.5$.

   * **Advertencia en métricas (*Warning*):** $4.5 \le C < 7.0$.

   * **Óptimo:** $C \ge 7.0$.

   * Si se utiliza degradado lineal en los módulos, $C$ se evalúa usando el color del degradado con luminancia más cercana al fondo (peor caso).

   * **Polaridad:** Por defecto se exige $L_{\text{background}} > L_{\text{foreground}}$, salvo que se habilite `allow_inverted = true`.

### 2.4 Contratos de Datos e Interfaz MCP

#### Esquema de Perfil de Marca (`brands/*.toml`)

```
[meta]
id = "acme-corporate"
description = "Tarjeta blanca con módulos redondeados y degradado azul corporativo"

[palette]
foreground = "#0F172A"
foreground_gradient_end = "#1D4ED8"   # Opcional
gradient_angle_deg = 45.0
background = "#FFFFFF"
eye_outer_color = "#0F172A"           # Opcional (hereda foreground)
eye_inner_color = "#2563EB"           # Opcional (hereda foreground)
allow_inverted = false

[geometry]
module_style = "rounded"              # square | dots | rounded | fluid
module_radius_ratio = 0.35            # Aplicable a rounded (0.0..=0.5)
eye_outer_style = "rounded"           # square | circle | rounded
eye_inner_style = "dot"               # square | dot | diamond
quiet_zone_modules = 4                # Mínimo 4
min_qr_version = 4                    # Opcional (1..=40)

[logo]
enabled = true
path = "logos/acme-mark.svg"          # Relativo a --assets-dir
max_area_ratio = 0.18                 # Tope duro: 0.22
padding_modules = 1
container_shape = "squircle"          # none | square | circle | squircle
container_bg = "#FFFFFF"

[frame]
template = "card-bottom-cta"          # none | minimal-border | card-bottom-cta | badge-top-cta
border_color = "#E2E8F0"
cta_bg_color = "#0F172A"
cta_text_color = "#FFFFFF"
font_path = "fonts/Inter-SemiBold.ttf"
default_cta = "ESCANEAR"
corner_radius_px = 28

[output_defaults]
embed_hyperlink = true
raster_size_px = 1024


```

#### Herramientas MCP Expuestas

1. **`qr_list_presets`**

   * **Input:** `{}`

   * **Output:** Lista de perfiles disponibles en `--brands-dir`, logos disponibles en `--assets-dir/logos`, fuentes en `--assets-dir/fonts` y plantillas de marco soportadas.

2. **`qr_generate`**

   * **Input Schema (JSON):**

     ```
     {
       "payload": "https://tudominio.com/campana",
       "brand_id": "acme-corporate",
       "output_basename": "campana-q2",
       "formats": ["svg", "png"],
       "overrides": {
         "cta_text": "VER CATÁLOGO",
         "embed_hyperlink": true,
         "raster_size_px": 1024,
         "logo_path": null,
         "ecc_level": "H"
       },
       "include_preview": false
     }
     
     
     ```

   * **Output Exitoso:**

     ```
     {
       "status": "ok",
       "outputs": {
         "svg": "campana-q2.svg",
         "png": "campana-q2.png"
       },
       "metrics": {
         "payload": "https://tudominio.com/campana",
         "qr_version": 4,
         "matrix_size": 33,
         "ecc_level": "H",
         "logo_area_ratio": 0.162,
         "min_contrast_ratio": 11.8,
         "verified_native": true,
         "verified_downscaled_256px": true,
         "duration_ms": 64
       },
       "warnings": []
     }
     
     
     ```

3. **`qr_verify`**

   * **Input:** `{ "file_path": "campana-q2.png", "expected_payload": "https://tudominio.com/campana" }`

   * **Output:** Estado de decodificación, payload encontrado, coincidencia exacta y métricas básicas de contraste/resolución.

#### Taxonomía de Errores Auto-Corregibles para Agentes

| Código de Error | Causa | Remediación Automática Sugerida | 
| ----- | ----- | ----- | 
| `ERR_INVALID_URL` | Esquema prohibido o URL mal formada | Reemplazar por una URL `https://` válida. | 
| `ERR_PATH_SANDBOX` | Ruta fuera de los directorios permitidos | Usar rutas relativas válidas listadas en `qr_list_presets`. | 
| `ERR_LOW_CONTRAST` | Contraste $C < 4.5$ o polaridad invertida sin permiso | Oscurecer `foreground` o aclarar `background` hasta lograr $C \ge 7.0$. | 
| `ERR_LOGO_TOO_LARGE` | $R_{\text{logo}} > 0.22$ o colisión con patrones estructurales | Reducir `max_area_ratio` a $\le 0.18$ o aumentar `min_qr_version`. | 
| `ERR_ASSET_UNSAFE` | Logo SVG contiene scripting o supera límite de tamaño/píxeles | Proveer un SVG vectorial limpio o PNG menor a $4096 \times 4096\text{ px}$. | 
| `ERR_VERIFY_DECODE_FAILED` | `rqrr` no logró decodificar la salida o el texto difiere | Reducir estilizado (`dots` a `rounded`), bajar área del logo o incrementar contraste. | 

### 2.5 Modelo de Amenazas y Seguridad

* **Inyección XSS en SVG:** Todo valor interpolado en atributos (`href`, `aria-label`, `<text>`) pasa por escape XML estricto (`&`, `<`, `>`, `"`, `'`) y validación de esquema URL vía crate `url`.

* **SSRF / XXE en Logos SVG:** Se desactiva la resolución de recursos externos en `usvg::Options` (`resources_dir = None`, image resolver bloqueado para URLs remotas). Solo se acepta geometría vectorial pura y Data URIs raster validadas en memoria.

* **Path Traversal desde Agentes IA:** Cada ruta recibida por MCP se normaliza con `std::fs::canonicalize` (o resolución segura de ancestros para archivos nuevos) y se verifica `path.starts_with(&sandbox_root)` antes de cualquier operación de lectura o escritura.

* **Denegación de Servicio (Decompression Bombs):** Límite duro en lectura de logos de entrada (ej. máx. $5\text{ MB}$ en disco y dimensiones máximas de $4096 \times 4096\text{ px}$ antes de decodificar píxeles con `image::Limits`).

### 2.6 Estrategia TDD (Test-Driven Development) y Pirámide de Pruebas

El desarrollo seguirá estrictamente el ciclo **Red** $\rightarrow$ **Green** $\rightarrow$ **Refactor** por cada invariante crítica antes de escribir el código de renderizado o MCP:

1. **Nivel 1 — Pruebas Unitarias Deterministas (`qr-core`):**

   * Validación de cálculo de luminancia y contraste contra vectores de prueba oficiales WCAG 2.1.

   * Verificación del clasificador semántico de módulos para versiones $1$, $2$, $7$ (con *version info*) y $40$: comprobar conteo exacto de módulos `Finder` ($3 \times 7 \times 7 = 147$), separadores, *timing patterns* y *alignment patterns*.

   * Pruebas de rechazo de URLs maliciosas (`javascript:alert(1)`, `data:text/html,...`, URLs con comillas y tags XML).

2. **Nivel 2 — Property-Based Testing (`proptest`):**

   * Generar cientos de URLs aleatorias de longitudes entre $10$ y $500$ caracteres y verificar que: (a) el *knockout* nunca toca ningún patrón estructural, (b) $Q \ge 4$ siempre se respeta, y (c) el ratio $R_{\text{logo}}$ reportado coincide exactamente con el conteo real de módulos eliminados.

3. **Nivel 3 — Snapshot Testing (`insta`) en `qr-render`:**

   * Congelar la salida SVG para cada combinación de estilo (`square`, `dots`, `rounded`, `fluid`) y plantilla de marco. Cualquier cambio involuntario en geometría, `viewBox` o atributo `<a href>` rompe el pipeline de CI de inmediato.

4. **Nivel 4 — Pruebas de Estrés Óptico en Lazo Cerrado (`qr-verify`):**

   * Matriz combinatoria de integración: 4 estilos de módulo $\times$ 3 estilos de ojos $\times$ 4 plantillas de marco $\times$ 2 tipos de logo (SVG y PNG con canal alfa).

   * Cada combinación debe decodificar exactamente en: (a) PNG nativo $1024\text{ px}$, (b) PNG reducido a $256\text{ px}$, y (c) imagen con leve desenfoque gaussiano simulando foco imperfecto de cámara móvil.

5. **Nivel 5 — Pruebas de Contrato MCP (`qr-app`):**

   * Levantar el binario real como subproceso en modo `qr-forge mcp`, enviar tramas JSON-RPC 2.0 por `stdin` y asertar respuestas válidas en `stdout`, confirmando cero contaminación de logs en `stdout` y bloqueo efectivo de intentos de *path traversal*.

## Parte 3: ADRs (Architecture Decision Records)

### ADR-001: Arquitectura SVG-First con Rasterización Pura en Rust (`resvg` + `tiny-skia`)

* **Estado:** Aceptado.

* **Contexto:** Necesitamos soportar simultáneamente salidas vectoriales con `<a href>` incrustado, impresión sin pérdida y formatos raster (PNG/WebP) para verificación óptica y uso en redes/documentos, sin depender de software externo en el host.

* **Decisión:** Generar siempre un documento SVG 2 determinista como fuente de verdad única y rasterizarlo en memoria con `usvg` + `resvg` + `tiny-skia` + `fontdb`.

* **Alternativas descartadas:**

  * *Headless Chrome / Playwright:* Pesado, lento, difícil de empaquetar para agentes y con superficie de ataque enorme.

  * *Cairo / librsvg / ImageMagick:* Dependencias dinámicas en C frágiles entre distribuciones Linux, macOS y Windows.

  * *Dibujo raster directo únicamente:* Pierde escalabilidad vectorial y elimina la capacidad de incrustar hipervínculos SVG 2.

* **Consecuencias:** Binario único portable, renderizado seguro sin JavaScript ni peticiones de red y paridad exacta entre el SVG entregado y el PNG verificado. El único compromiso es limitar las plantillas de marco al subconjunto SVG soportado por `usvg` (que cubre totalmente paths, degradados, sombras, máscaras y texto).

### ADR-002: `qrcodegen` (Project Nayuki) + Clasificador Semántico Propio

* **Estado:** Aceptado.

* **Contexto:** Requerimos cumplimiento estricto de ISO/IEC 18004 con el menor árbol de dependencias posible y control granular por módulo para aplicar branding avanzado sin dañar la decodificación.

* **Decisión:** Utilizar el port oficial en Rust de `qrcodegen` (licencia MIT, 0 dependencias) para calcular la matriz booleana y construir sobre ella un clasificador de roles en `qr-core` que identifique patrones funcionales según la especificación ISO/IEC 18004.

* **Alternativas descartadas:**

  * *`fast_qr`:* Ofrece atajos convenientes de renderizado, pero acopla las decisiones visuales a su API interna y limita el control sobre *knockout* semántico, marcos con tipografía y degradados complejos.

  * *Implementar Reed-Solomon desde cero:* Alto riesgo de bugs sutiles en máscaras o formatos de versión sin beneficio práctico frente a código auditado con 0 dependencias.

* **Consecuencias:** Código núcleo minimalista, fácil de auditar y control absoluto sobre la estética y la seguridad geométrica de cada módulo.

### ADR-003: Separación Estricta entre Creatividad del Agente IA y Geometría Determinista + Verificación en Lazo Cerrado

* **Estado:** Aceptado.

* **Contexto:** Los agentes IA suelen alucinar dimensiones, elegir combinaciones de bajo contraste o intentar modificar imágenes QR con modelos generativos, produciendo códigos estéticamente atractivos pero imposibles de escanear.

* **Decisión:** Prohibir cualquier modificación generativa sobre la matriz QR. Toda operación visual ocurre mediante parámetros acotados en `qr-forge`, y ninguna generación retorna éxito sin superar la verificación óptica de `rqrr` en resolución nativa y reducida ($256\text{ px}$).

* **Alternativas descartadas:**

  * *Generación sin verificación posterior ("fire and forget"):* Riesgo inaceptable de imprimir o distribuir QRs rotos.

  * *Verificación mediante LLM multimodal (Vision):* Los modelos de visión no decodifican códigos QR con fiabilidad criptográfica/determinista y consumen tokens/latencia innecesarios.

* **Consecuencias:** Incremento mínimo de latencia ($\sim 15\text{–}40\text{ ms}$ para decodificar) a cambio de una garantía determinista de lectura y capacidad de auto-corrección por parte del agente.

### ADR-004: Binario Único Dual (CLI + Servidor MCP sobre `stdio`) con Perfiles TOML Versionados

* **Estado:** Aceptado.

* **Contexto:** Los flujos con agentes varían según el entorno: algunos operan vía clientes MCP nativos y otros ejecutan comandos de shell en un sandbox. Además, pasar 15–20 parámetros visuales en cada prompt desperdicia tokens y rompe la consistencia de marca.

* **Decisión:** Compilar un único ejecutable (`qr-forge`) que ofrezca subcomandos CLI y un subcomando `mcp` sobre transporte `stdio` (JSON-RPC 2.0) con solo 3 herramientas (`qr_list_presets`, `qr_generate`, `qr_verify`), apoyado en perfiles declarativos `brands/*.toml`.

* **Alternativas descartadas:**

  * *Mantener dos binarios separados (CLI y daemon MCP):* Duplica empaquetado y deriva entre versiones.

  * *Exponer 10+ herramientas MCP granulares:* Aumenta la carga de contexto del agente y la probabilidad de llamadas erróneas.

* **Consecuencias:** Menor consumo de tokens, consistencia visual de marca garantizada por Git y adopción inmediata desde cualquier cliente MCP o agente con terminal.

### ADR-005: Sandbox de Sistema de Archivos y Saneamiento Estricto de Activos

* **Estado:** Aceptado.

* **Contexto:** Al delegar la invocación a agentes autónomos, existe riesgo de *prompt injection* que intente leer archivos sensibles del host (ej. `/etc/passwd` o `~/.ssh`) pasándolos como `logo_path` o sobrescribir archivos críticos vía `output_basename`.

* **Decisión:** Exigir rutas base explícitas (`--brands-dir`, `--assets-dir`, `--output-dir`), rechazar rutas absolutas y componentes `..` en inputs MCP, verificar la ruta canónica final contra el prefijo del sandbox y limitar tamaño/dimensiones de activos.

* **Consecuencias:** Aislamiento robusto frente a entradas maliciosas o errores del agente sin requerir contenedores obligatorios para el uso local diario.

### ADR-006: Escalado Automático de Versión QR y *Module Knockout* Alineado a Grilla

* **Estado:** Aceptado.

* **Contexto:** En URLs cortas (ej. `https://a.co/1`), `qrcodegen` genera una Versión 1 ($21 \times 21$ módulos), donde incluso un logotipo pequeño colisiona con los *finder patterns* o elimina demasiados *codewords* útiles.

* **Decisión:** Cuando un perfil incluye logotipo, el motor fuerza `Ecc::High`, alinea el recorte de módulos exactamente a la grilla entera de módulos (evitando módulos partidos visualmente) y sube automáticamente la versión mínima del QR (por defecto $v \ge 4$, $33 \times 33$ módulos) si la versión natural no puede respetar simultáneamente el área solicitada y la exclusión de patrones estructurales.

* **Consecuencias:** Logotipos visualmente limpios con halo simétrico y alta resiliencia en cámaras móviles reales, a costa de una matriz ligeramente más densa únicamente cuando la URL original era extremadamente corta.

## Parte 4: Roadmap de Desarrollo Completo

### Resumen de Fases

| Fase | Nombre | Objetivo Principal | Duración Estimada | 
| ----- | ----- | ----- | ----- | 
| **Fase 0** | Fundación y Harness TDD | Workspace Rust, CI local, fixtures y esquema de configuración | 2 días | 
| **Fase 1** | Núcleo Determinista y Verificación | `qr-core` + `qr-verify` con 100 % de invariantes cubiertas | 4 días | 
| **Fase 2** | Motor Vectorial y Branding | `qr-render` (estilos, ojos, *knockout*, logos, marcos y `resvg`) | 6 días | 
| **Fase 3** | Interfaz Dual CLI + MCP y Sandbox | `qr-app`, perfiles TOML, 3 tools MCP y errores auto-corregibles | 5 días | 
| **Fase 4** | Endurecimiento, Seguridad y Estrés Óptico | Suites `proptest`, fuzzing de SVG/rutas, benchmark y empaquetado | 3 días | 

### Detalle por Fase, Entregables y Definition of Done (DoD)

#### Fase 0: Fundación y Harness TDD

* **Tareas:**

  * Inicializar el Cargo Workspace (`qr-core`, `qr-render`, `qr-verify`, `qr-app`) en Rust Edition 2024.

  * Configurar `clippy` estricto (`-D warnings`), `rustfmt`, `insta` (snapshots) y `proptest`.

  * Crear el directorio de fixtures (`brands/default.toml`, un isotipo SVG limpio, un logo PNG transparente y una fuente Open Source embebida como `Inter` o `Plus Jakarta Sans`).

* **Definition of Done (DoD):** `cargo test --workspace` y `cargo clippy --workspace --all-targets` pasan en verde en menos de 10 segundos.

#### Fase 1: Núcleo Determinista y Puerta de Verificación (`qr-core` + `qr-verify`)

* **Tareas:**

  * Implementar validación estricta de payloads y URLs (`UrlPolicy`).

  * Implementar cálculo de luminancia y contraste WCAG 2.1 con pruebas unitarias sobre vectores conocidos.

  * Integrar `qrcodegen` y construir `AnnotatedMatrix` con clasificación exacta de cada coordenada (`Finder`, `Separator`, `Alignment`, `Timing`, `Format`, `Version`, `Data`).

  * Implementar el cálculo de caja de *knockout* centrada, auto-escalado de versión mínima y validación de $R_{\text{logo}} \le 0.22$.

  * Construir `qr-verify` usando `rqrr` + `image` (verificación en escala nativa y *downscale* $256\text{ px}$).

* **Definition of Done (DoD):** Tests unitarios y `proptest` validan que 100 % de las matrices generadas con y sin *knockout* cumplen todas las invariantes y decodifican exactamente al texto de entrada.

#### Fase 2: Motor Vectorial y Branding (`qr-render`)

* **Tareas:**

  * Construir el generador SVG tipado con escape XML estricto y soporte opcional de `<a href="...">`.

  * Implementar renderizadores de módulos: `square`, `dots`, `rounded` y `fluid` (conexión orgánica según vecindario de 4 direcciones).

  * Implementar renderizadores independientes para ojos (`eye_outer_style` y `eye_inner_style`) y soporte de `<linearGradient>`.

  * Implementar carga, saneamiento y composición de logotipos:

    * Logos `.svg`: parseo/validación con `usvg` sin red y re-serialización o rasterizado de alta resolución encapsulado.

    * Logos `.png`/`.webp`/`.jpg`: límites anti-bomb, recorte con forma (`square`, `circle`, `squircle`), reescalado Lanczos3 y embebido Base64.

  * Implementar las 4 plantillas de marco (`none`, `minimal-border`, `card-bottom-cta`, `badge-top-cta`) con medición/centrado de texto CTA usando `fontdb`.

  * Conectar rasterización final con `resvg` + `tiny-skia` hacia PNG y WebP.

* **Definition of Done (DoD):** Snapshots `insta` aprobados para todas las plantillas y estilos; toda la matriz combinatoria de estrés óptico pasa `qr-verify` sin fallos.

#### Fase 3: Interfaz Dual CLI + MCP y Sandbox (`qr-app`)

* **Tareas:**

  * Implementar el módulo `SandboxPaths` (validación estricta contra `--brands-dir`, `--assets-dir` y `--output-dir`).

  * Implementar el cargador de perfiles `brands/*.toml` con fusión de `overrides` y validación temprana.

  * Exponer subcomandos CLI con `clap`:

    * `qr-forge presets`

    * `qr-forge generate --payload <URL> --brand <ID> --out <NAME> --format svg,png`

    * `qr-forge verify --file <PATH> --expected <URL>`

    * `qr-forge mcp --brands-dir ... --assets-dir ... --output-dir ...`

  * Implementar el servidor MCP sobre `stdio` (con `rmcp` y esquemas generados vía `schemars`), garantizando que `tracing` escriba únicamente en `stderr`.

  * Implementar respuestas estructuradas con códigos de error y array `remediation` accionable.

* **Definition of Done (DoD):** Pruebas end-to-end que ejecutan el binario en modo `mcp` validan las 3 herramientas, verifican el ciclo de error + auto-corrección en 1 reintento y bloquean todos los intentos de escape de sandbox.

#### Fase 4: Endurecimiento, Seguridad y Liberación v1.0

* **Tareas:**

  * Suite de pruebas adversarias: logos SVG maliciosos (con `<script>`, `<image href="https://...">`, XML malformado), URLs con caracteres Unicode/Punycode y payloads de longitud extrema.

  * Benchmarking con `criterion` para verificar el presupuesto de latencia ($< 200\text{ ms}$ en PNG $1024\text{ px}$).

  * Documentación de integración para clientes MCP (ejemplo de configuración `mcpServers` en JSON para agentes locales) y perfiles de compilación `release` optimizados (`lto = "thin"`, `strip = true`).

* **Definition of Done (DoD):** Binario único release compilado, auditado con `cargo audit` / `cargo deny`, con 0 vulnerabilidades conocidas y validación exitosa desde un cliente MCP real.

## Anexo Práctico: Arranque Rápido del Workspace

### `Cargo.toml` Raíz Recomendado

```
[workspace]
resolver = "2"
members = [
    "crates/qr-core",
    "crates/qr-render",
    "crates/qr-verify",
    "crates/qr-app",
]

[workspace.package]
version = "0.1.0"
edition = "2024"
license = "MIT"

[workspace.dependencies]
base64 = "0.22"
clap = { version = "4", features = ["derive"] }
fontdb = "0.23"
image = { version = "0.25", default-features = false, features = ["png", "jpeg", "webp"] }
qrcodegen = "1.8"
resvg = "0.45"
rmcp = { version = "0.1", features = ["server", "transport-io"] }
rqrr = "0.9"
schemars = "0.8"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "2"
tiny-skia = "0.11"
tokio = { version = "1", features = ["rt-multi-thread", "macros", "io-std"] }
toml = "0.8"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
url = "2"
usvg = "0.45"

[profile.release]
lto = "thin"
codegen-units = 1
strip = true
opt-level = 3


```

### Ejemplo de Registro del Servidor MCP para un Agente IA

```
{
  "mcpServers": {
    "qr-forge": {
      "command": "/ruta/absoluta/a/qr-forge",
      "args": [
        "mcp",
        "--brands-dir", "/ruta/proyecto/brands",
        "--assets-dir", "/ruta/proyecto/assets",
        "--output-dir", "/ruta/proyecto/out"
      ]
    }
  }
}


```