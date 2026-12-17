# Guía de Endurecimiento Arquitectónico, Mitigación y Escalabilidad: `qr-forge`

**Anexo Técnico v1.1: Invulnerabilidad Operativa, Cierre de Puntos Ciegos, Ingeniería Rust AI-Native y Horizontes de Escalabilidad**

| Campo | Valor |
| :--- | :--- |
| **Documento Complementario de** | `qr-forge-prd-tdd-adr-roadmap.md` (v1.0.0) |
| **ID de Documento** | `ARC-HARDENING-02` |
| **Versión** | 1.1.0 |
| **Objetivo** | Llevar el diseño base a grado de producción invulnerable y superar sistemáticamente a stacks TS/JS y Python |
| **Audiencia** | Arquitectos de Software, Ingenieros Rust y Agentes de Desarrollo IA |

---

## 1. Auditoría de Puntos Ciegos y Mitigaciones de Grado Producción

Una arquitectura inicial limpia suele fallar en producción por detalles en las fronteras entre librerías. Esta sección cierra los **4 puntos ciegos críticos** detectados en el diseño base v1.0.0 y establece controles mecánicos obligatorios para que ningún cambio futuro reintroduzca vulnerabilidades o fallos de escaneo.

### 1.1. Verificación Óptica Dual-Engine (`rqrr` + `rxing`)

Depender exclusivamente de `rqrr` (derivado de `quirc`) introduce un riesgo asimétrico: es excelente para validar cumplimiento estricto de grilla, pero su binarizador local tiende a producir falsos negativos cuando el QR combina módulos circulares (`dots`), gradientes suaves o *knockout* central cercano al $18\text{ \%}$. Inversamente, depender solo de un decodificador excesivamente permisivo podría aprobar códigos frágiles frente a cámaras antiguas.

#### Diseño de Verificación en Dos Niveles y Múltiples Condiciones

El crate `qr-verify` debe implementar un **Consenso Dual-Engine** en Rust puro (sin bindings C++):

1. **Motor A (`rqrr` — linaje `quirc`):** Actúa como auditor estricto de geometría, contraste local y alineación de *finder patterns*.
2. **Motor B (`rxing` — port Rust puro de ZXing):** Actúa como simulador de tolerancia moderna frente a módulos estilizados, oclusión por logotipo y corrección Reed-Solomon agresiva.

#### Matriz de Política de Verificación

| Perfil de Rigor | Motores Requeridos | Pruebas Ópticas Ejecutadas | Uso Recomendado |
| :--- | :--- | :--- | :--- |
| **`strict` (Por defecto)** | `rqrr` **Y** `rxing` deben decodificar el payload idéntico | (1) Nativo ($1024\text{ px}$), (2) Reducido ($256\text{ px}$), (3) Desenfoque gaussiano leve ($\sigma = 0.8\text{ px}$) | Impresión física, empaques, señalética, distribución oficial |
| **`branded_tolerant`** | `rxing` obligatorio; `rqrr` reportado como advertencia estructurada | (1) Nativo ($1024\text{ px}$), (2) Reducido ($256\text{ px}$), (3) Contraste reducido al $80\text{ \%}$ | Diseños de alta estilización (`dots` o `fluid` + degradados) en pantalla digital |

* **Regla de Oro:** Si `rxing` falla en cualquier prueba, la generación se aborta sin excepción (`ERR_VERIFY_DECODE_FAILED`). Si solo `rqrr` falla en modo `strict`, el error incluye `suggestion: "Switch module_style to 'rounded' or reduce logo_area_ratio"` para que el agente se auto-corrija.

---

### 1.2. Desacoplamiento de Serialización Vectorial (SVG Estático vs. SVG Interactivo `<a href>`)

`resvg` / `usvg` implementa deliberadamente el **subconjunto estático de SVG** y excluye elementos interactivos como `<a>`, `<script>` y `<view>`. Envolver la matriz QR dentro de `<a href="...">` antes de enviarla a `resvg` provoca la pérdida del subárbol o comportamiento indefinido durante la rasterización y verificación.

#### Patrón de Doble Emisión desde un Modelo Intermedio (`VectorScene`)

`qr-render` nunca construye una única cadena XML monolítica. En su lugar, construye una representación estructurada `VectorScene` con capas explícitas (`defs`, `frame_layer`, `quiet_zone_layer`, `qr_modules_layer`, `qr_eyes_layer`, `logo_layer`, `cta_layer`) y expone dos serializadores puros:

```text
                    ┌──► to_static_svg() ───────► usvg / resvg ──► PNG / WebP + qr-verify
  VectorScene ──────┤
                    └──► to_interactive_svg() ──► Envuelve capas internas en <a href="...">
                                                   ──► Archivo final .svg en disco
```

* **Garantía de Paridad Geométrica:** Ambos serializadores emiten exactamente los mismos atributos `viewBox`, `<defs>`, `<path>` y coordenadas. La única diferencia estructural es el nodo envolvente `<a href="..." target="_blank" rel="noopener noreferrer">` sobre el grupo visual interno en la salida `.svg` cuando `embed_hyperlink = true`.
* **Validación XML previa:** El serializador interactivo aplica escape estricto (`&`, `<`, `>`, `"`, `'`) y verifica el tipo `ValidatedHttpsUrl` en tiempo de compilación.

---

### 1.3. Cortafuegos de Sanitización para Logos SVG y Raster Externos

Cuando operan Agentes IA, un logotipo de entrada puede provenir de descargas externas, herramientas de diseño o salidas de otros agentes. Concatenar texto SVG crudo dentro del QR maestro abre tres vectores críticos: XSS/SSRF, *Billion Laughs* (explosión de entidades XML) y desbordamiento visual por estilos CSS globales que colisionan con el SVG padre.

#### Pipeline de Ingesta Segura de Activos (`AssetSanitizer`)

1. **Límites previos al parseo (Pre-Parse Gate):**
   * Tamaño máximo en disco: $5\text{ MiB}$.
   * Para imágenes raster (`image` crate): configurar `image::Limits` con dimensiones máximas de $4096 \times 4096\text{ px}$ y límite de memoria de decodificación de $64\text{ MiB}$ para bloquear *decompression bombs*.
2. **Aislamiento de Logos `.svg` mediante `usvg`:**
   * Parsear el logo en un `usvg::Tree` independiente con `resources_dir = None`, sin resolución de imágenes externas y sin acceso a fuentes del sistema operativo.
   * `usvg` elimina automáticamente `<script>`, atributos `on*`, `<foreignObject>`, entidades externas y aplica cotas duras contra bombas XML ($1\,000\,000$ de nodos y profundidad máxima de $1024$).
   * **Estrategia de incrustación segura:**
     * *Modo por defecto (Aislamiento Total):* Rasterizar el `usvg::Tree` del logo en un pixmap RGBA a alta densidad ($4\times$ la resolución objetivo del logo, mínimo $512 \times 512\text{ px}$), recortar con la máscara de marca (`square`, `circle`, `squircle`) e incrustarlo como `<image href="data:image/png;base64,..."/>`. Esto garantiza aislamiento absoluto de estilos CSS y determinismo idéntico en todos los visores SVG y navegadores.
     * *Modo vectorial puro (`preserve_vector_logo = true`, solo para logos internos auditados):* Re-serializar exclusivamente la geometría simplificada del árbol `usvg` (paths planos con IDs prefijados `logo-` para evitar colisión de `<defs>`).

---

### 1.4. Higiene del Servidor MCP sobre `stdio`, Semántica de Errores y Caché de `fontdb`

El SDK oficial de Rust `rmcp` ofrece madurez Tier 1, pero requiere disciplina explícita para operar sin fallos en sesiones largas de agentes:

1. **Inviolabilidad de `stdout`:**
   * En modo `qr-forge mcp`, `stdout` transporta exclusivamente tramas JSON-RPC 2.0 delimitadas por nueva línea.
   * Configurar `tracing_subscriber` explícitamente hacia `std::io::stderr`.
   * Activar `#![deny(clippy::print_stdout)]` en el crate `qr-app` (permitiendo `print!` únicamente en módulos CLI explícitamente marcados con `#[allow(clippy::print_stdout)]`).
2. **Separación entre Error de Protocolo y Error de Dominio Recuperable:**
   * *Error JSON-RPC (`Err(McpError)`):* Reservado solo para fallos de transporte, argumentos que violan el JSON Schema o fallos internos irrecuperables de I/O.
   * *Error de Dominio (`Ok(CallToolResult::error(...))`):* Todo rechazo por contraste insuficiente, logo demasiado grande, URL bloqueada o fallo de decodificación se retorna como resultado estructurado de herramienta con `isError: true`, código de error estable y array `remediation`. Esto permite al LLM leer el diagnóstico y corregir sus parámetros en el siguiente turno sin que el cliente MCP aborte la herramienta.
3. **Caché Inmutable de `fontdb` y Determinismo Tipográfico:**
   * Nunca invocar `fontdb.load_system_fonts()` en producción: añade latencia por llamada y rompe la reproducibilidad entre Windows, macOS y Linux.
   * Al arrancar el binario, cargar únicamente las fuentes presentes en `--assets-dir/fonts` (más una fuente de respaldo embebida en el binario vía `include_bytes!`) en un `Arc<fontdb::Database>` compartido entre todas las peticiones.

---

## 2. Neutralización de Brechas frente a TypeScript/JS y Python

Rust supera estructuralmente a TS/JS y Python en distribución (binario único sin DLLs/runtimes), consumo de RAM en reposo ($\approx 5\text{ a }15\text{ MiB}$ vs. $50\text{ a }100\text{ MiB}$), eliminación de puentes FFI hacia `resvg` y seguridad de memoria. Sin embargo, existen **4 áreas donde TS/JS o Python suelen tener ventaja inicial**. Esta tabla establece las prácticas exactas para cerrar cada brecha:

| Brecha / Ventaja del Stack Adversario | Causa Raíz | Estrategia de Mitigación en `qr-forge` (Rust) | Resultado Neto |
| :--- | :--- | :--- | :--- |
| **1. Velocidad de iteración visual** (TS/JS permite editar CSS/SVG y ver cambios al instante) | Recompilar Rust para ajustar radios, márgenes o colores frena el diseño de marcos | Externalizar el $100\text{ \%}$ de tokens visuales en `brands/*.toml` + implementar un subcomando de desarrollo `qr-forge preview --watch brands/mi-marca.toml` que regenera en $< 50\text{ ms}$ al guardar el TOML + snapshots visuales con `insta`. | Iteración de diseño en tiempo real **sin recompilar Rust**. |
| **2. Edición de imagen avanzada / IA** (Python domina en OpenCV, recorte de fondo con redes neuronales y filtros fotográficos) | El ecosistema Rust no busca replicar PyTorch/OpenCV completo dentro de un generador QR | **Frontera limpia de herramientas (MCP Composable):** `qr-forge` mantiene exclusivamente transformaciones deterministas (recorte geométrico, padding, Lanczos3, conversión a monocromo/duotono). Si un agente necesita quitar fondo a una foto o ilustrar un póster, invoca un servicio/tool especializado externo y pasa el PNG transparente resultante a `qr-forge`. | Se aprovecha Python/IA donde aporta valor sin contaminar la confiabilidad ni el peso del binario Rust. |
| **3. Fricción para Agentes de Código IA** (Los LLM escriben JS/Python más rápido sin pelear con el *borrow checker*) | Ownership, lifetimes complejos y tiempos de compilación en proyectos mal estructurados | Diseñar APIs sin lifetimes complejos (preferir tipos propios con `Clone`/`Arc` en fronteras de configuración), añadir un archivo `AGENTS.md` con convenciones claras y usar el compilador + `clippy` como red de seguridad automática. | Menor tasa de bugs en producción que en TS/Python: si compila y pasa `cargo test`, las invariantes ópticas están garantizadas. |
| **4. Tiempos de compilación en TDD** (`resvg`, `image` y `rxing` son lentos si se compilan en `debug` sin optimizar) | Ejecutar tests de rasterización en `opt-level = 0` vuelve lenta la suite de pruebas | Configurar `[profile.dev.package."*"] opt-level = 2` en el `Cargo.toml` raíz: las dependencias pesadas se compilan una sola vez optimizadas, mientras tus crates internos compilan en $< 2\text{ s}$ con ejecución rápida. | Ciclo TDD (`cargo test`) casi tan ágil como Vitest o Pytest. |

---

## 3. ADRs Complementarios de Endurecimiento (ADR-007 a ADR-011)

Estos registros extienden y actualizan los ADRs 001–006 del documento base v1.0.0.

### ADR-007: Verificación Óptica Dual-Engine (`rqrr` + `rxing`)
* **Estado:** Aceptado (Actualiza ADR-003).
* **Contexto:** Pruebas empíricas muestran que `rqrr` puede rechazar QRs estilizados perfectamente legibles en iOS/Android, mientras que un solo motor permisivo oculta problemas de geometría fina.
* **Decisión:** Incorporar `rxing` junto a `rqrr` en `qr-verify` con política `strict` por defecto (ambos motores deben coincidir en nativo, $256\text{ px}$ y desenfoque leve $\sigma = 0.8\text{ px}$) y modo `branded_tolerant` opt-in.
* **Consecuencias:** Añade $\approx 15\text{ a }35\text{ ms}$ por generación y $\approx 1.5\text{ MiB}$ al binario final, a cambio de eliminar falsos negativos y garantizar compatibilidad casi universal con lectores reales.

### ADR-008: Pipeline Vectorial de Doble Emisión (SVG Estático vs. Interactivo)
* **Estado:** Aceptado (Actualiza ADR-001).
* **Contexto:** `resvg` solo procesa el subconjunto estático de SVG y no soporta `<a>`.
* **Decisión:** Introducir la estructura intermedia `VectorScene` en `qr-render` con emisión bifurcada: `to_static_svg()` alimenta `resvg` y `qr-verify`; `to_interactive_svg()` añade la capa `<a href="...">` exclusivamente al artefacto `.svg` exportado.
* **Consecuencias:** Cero conflictos con `resvg` y garantía de que la geometría verificada es idéntica a la geometría interactiva entregada.

### ADR-009: Sanitización Obligatoria de Logos SVG vía `usvg` y Rasterización Aislada
* **Estado:** Aceptado.
* **Contexto:** Incrustar texto SVG externo de forma cruda dentro del QR permite ataques XSS, colisión de estilos CSS y divergencias de renderizado entre navegadores.
* **Decisión:** Todo logo `.svg` atraviesa `usvg::Tree::from_data` sin acceso a red ni fuentes del SO y se rasteriza a alta densidad ($4\times$) antes de incrustarse como Data URI PNG saneado por defecto.
* **Consecuencias:** Bloquea por diseño cualquier script, entidad XML maliciosa o fuga CSS, manteniendo calidad visual nítida tanto en pantalla Retina como en impresión a $300\text{ DPI}$.

### ADR-010: Higiene de Transporte MCP `stdio`, Errores Recuperables y `fontdb` Inmutable
* **Estado:** Aceptado (Actualiza ADR-004).
* **Contexto:** Cualquier salida accidental a `stdout` rompe JSON-RPC, y recargar fuentes del SO en cada invocación degrada la latencia y la reproducibilidad multiplataforma.
* **Decisión:** Prohibir `print_stdout` vía lint de compilación en el módulo MCP, enrutar todo `tracing` a `stderr`, devolver fallos de guardrails como `CallToolResult::error` estructurado y precargar una única `Arc<fontdb::Database>` sin fuentes del SO.
* **Consecuencias:** Sesiones MCP estables a largo plazo, latencia predecible y renderizado tipográfico idéntico en Linux, macOS y Windows.

### ADR-011: Arquitectura Feature-Gated Preparada para Compilación Nativa y WebAssembly
* **Estado:** Aceptado.
* **Contexto:** `qr-core` y `qr-render` contienen lógica pura reutilizable en navegadores o funciones Edge (Cloudflare Workers / Fastly Compute), pero `tokio`, `clap` y el sistema de archivos impiden compilar un binario monolítico a WASM.
* **Decisión:** Mantener `qr-core` 100 % libre de I/O y aislar la lectura de archivos y paralelismo nativo detrás de *Cargo feature flags* (`native-io`, `batch-parallel`, `wasm`).
* **Consecuencias:** Permite habilitar un target `wasm32-unknown-unknown` en el futuro sin refactorizar el motor de generación ni duplicar código en TypeScript.

---

## 4. Prácticas de Desarrollo en Rust para Equipos Humanos + Agentes IA

Cuando el mantenimiento es asistido o ejecutado por agentes IA, el objetivo de la arquitectura de código es **mover la mayor cantidad posible de reglas de negocio desde la documentación hacia el compilador**.

### 4.1. Patrón *Typestate* y *Newtype*: "Hacer Irrepresentables los Estados Inválidos"

En lugar de pasar `String` y `f32` crudos entre funciones (donde un agente puede olvidar validar una URL o escribir un QR sin verificarlo), el dominio impone una máquina de estados verificada en tiempo de compilación:

```text
  GenerateRequest (JSON / CLI crudo)
         │  validate()  ──► ValidatedHttpsUrl, SafeSandboxPath, ContrastRatio (>= 4.5)
         ▼
  ValidatedSpec
         │  encode_and_layout()
         ▼
  VectorScene
         │  render_and_verify()  ──► Ejecuta resvg + rqrr + rxing
         ▼
  VerifiedArtifacts   (constructor privado dentro de qr-verify)
         │  commit_to_sandbox()  ──► Única función autorizada a escribir en disco
         ▼
  GenerationReceipt
```

* **Por qué supera a TS/Python:** En TypeScript o Python, un agente puede borrar accidentalmente la llamada `verify()` durante un refactor y los tests unitarios aislados podrían no notarlo. En Rust, si `commit_to_sandbox` exige un valor de tipo `VerifiedArtifacts` cuyo constructor solo es accesible tras superar `qr-verify`, **el código simplemente no compila si se intenta eludir la puerta de verificación**.

### 4.2. Modo Diagnóstico Visual (`--debug-overlay`)

Para acelerar la resolución de fallos cuando un diseño de marca complejo no pasa `qr-verify`, incluir un modo de depuración (activable en CLI o tests, nunca en salida de producción) que genera una imagen diagnóstica con capas semitransparentes:
* **Verde:** *Quiet Zone* reglamentaria ($Q \ge 4$).
* **Azul:** Patrones estructurales protegidos (*Finder*, *Alignment*, *Timing*, *Format*).
* **Rojo:** Caja de *knockout* del logotipo y porcentaje exacto de oclusión $R_{\text{logo}}$.
* **Amarillo:** Módulos de contraste marginal ($4.5 \le C < 7.0$).

### 4.3. Gobernanza de Lints y Cadena de Suministro

Para blindar el repositorio contra código descuidado y vulnerabilidades transitivas:

* **Lints obligatorios en tiempo de compilación:**
  * `forbid(unsafe_code)` en todo el workspace (cero bloques `unsafe` en código propio).
  * `deny(clippy::unwrap_used)` y `deny(clippy::expect_used)` en `src/` (permitidos solo en `#[cfg(test)]`).
  * `deny(clippy::print_stdout)` en módulos MCP.
  * `warn(clippy::pedantic)` activado en CI.
* **Higiene de dependencias:**
  * Desactivar `default-features` en `image` (habilitando solo `png`, `jpeg`, `webp`) y en `tokio` para minimizar superficie de ataque y tiempo de compilación.
  * Ejecutar `cargo audit` y `cargo deny check` (validando licencias MIT/Apache-2.0/BSD y bloqueando crates duplicadas o con CVE) en cada PR o ciclo de agente.

---

## 5. Arquitectura de Escalabilidad (4 Horizontes de Crecimiento)

El mismo núcleo (`qr-core` + `qr-render` + `qr-verify`) escala horizontal y verticalmente sin reescribir la lógica de negocio a lo largo de cuatro horizontes:

```text
  Horizonte 1               Horizonte 2               Horizonte 3               Horizonte 4
  MCP Local (stdio)   ──►   Batch CLI Masivo    ──►   Servicio / MCP HTTP ──►   WASM / Edge
  • 1 agente local          • rayon data-parallel     • rmcp Streamable HTTP    • wasm32 target
  • Arc<fontdb>             • Miles de QRs/min        • spawn_blocking +        • Preview 0 ms en
  • LRU caché logos         • Streaming JSONL           Semaphore acotado         navegador/Worker
```

### Horizonte 1: Operación Local de Baja Latencia (Agente Individual)
* **Caché en memoria acotada:** Almacenar en un caché LRU pequeño (ej. máximo $32$ entradas) los logos ya sanitizados y rasterizados (clave: `(ruta_canonica, mtime, hash_sha256, ancho_px)`) junto con la instancia única `Arc<fontdb::Database>`.
* **Impacto:** En sesiones donde un agente genera $20$ QRs consecutivos con el mismo perfil de marca, se evita releer disco, re-parsear el SVG del logo y recargar fuentes en cada llamada, bajando la latencia p50 a $< 40\text{ ms}$.

### Horizonte 2: Generación Masiva por Lotes (*Batch CLI*)
* **Paralelismo determinista con `rayon`:** Agregar un subcomando `qr-forge batch --input lote.jsonl --jobs N` (detrás del feature flag `batch-parallel`).
* **Rendimiento:** Al ser un proceso 100 % CPU-bound sin bloqueo global de intérprete (sin GIL como Python y sin límite single-thread de V8 en Node), un CPU de $8$ núcleos genera, estiliza y verifica con dual-engine entre $150$ y $350$ códigos QR de $1024 \times 1024\text{ px}$ por segundo.
* **Tolerancia a fallos parciales:** Cada línea del JSONL se procesa de forma independiente y emite un registro de auditoría con éxito o error estructurado, sin abortar el lote completo por una URL mal formada.

### Horizonte 3: Servidor Multi-Agente y Servicio HTTP (Streamable HTTP MCP)
Si múltiples agentes remotos o microservicios necesitan invocar `qr-forge` concurrentemente:
* **Transporte moderno:** Activar el transporte **Streamable HTTP** de `rmcp` sobre `axum`, con autenticación mediante *Bearer Token* o mTLS a nivel de proxy inverso.
* **Aislamiento crítico Async vs. CPU-Bound:** `resvg`, `rqrr` y `rxing` son operaciones puramente intensivas en CPU. **Nunca deben ejecutarse directamente en un worker thread de `tokio`**, pues bloquearían el *heartbeat* y otras conexiones HTTP.
  * Toda invocación debe despacharse mediante `tokio::task::spawn_blocking` protegida por un `tokio::sync::Semaphore` acotado a `num_cpus` (aplicando *backpressure* limpio con HTTP `429` o cola acotada ante picos de tráfico).
* **Almacenamiento efímero / S3:** En modo remoto, sustituir la escritura en disco local por un *trait* `ArtifactStore` (implementación `LocalSandboxStore` para uso local y `ObjectStorageStore` con URLs firmadas para la nube).

### Horizonte 4: Portabilidad WebAssembly y QR Dinámico Soberano
* **WASM (`qr-wasm`):** Exponer `generate_static_svg(spec_json)` y `generate_interactive_svg(spec_json)` compilados a `wasm32-unknown-unknown` para ofrecer una vista previa instantánea en un panel web propio o en Workers sin servidor backend.
* **Patrón de QR Dinámico 100 % Soberano:** Cuando necesites cambiar el destino de un QR ya impreso sin pagar servicios SaaS:
  1. Mantén un subdominio propio ultra-corto (ej. `https://r.tudominio.com/a7k`).
  2. `qr-forge` codifica esa URL corta (produciendo matrices de Versión 2 o 4 muy despejadas y fáciles de escanear).
  3. Un enrutador propio mínimo (Nginx, Caddy o Worker propio con KV versionado en Git) resuelve `/a7k` con `HTTP 307 Temporary Redirect` hacia el destino actual, preservando soberanía total y cero dependencia de terceros.

---

## 6. Actualización del `Cargo.toml` Endurecido y Checklist de Invulnerabilidad

### `Cargo.toml` Raíz Actualizado (v1.1 Endurecido)

```toml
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
rust-version = "1.85"

[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
unwrap_used = "deny"
expect_used = "deny"
print_stdout = "deny"
dbg_macro = "deny"
todo = "deny"

[workspace.dependencies]
base64 = "0.22"
clap = { version = "4", features = ["derive"] }
fontdb = "0.23"
image = { version = "0.25", default-features = false, features = ["png", "jpeg", "webp"] }
lru = "0.12"
qrcodegen = "1.8"
rayon = "1.10"
resvg = "0.45"
rmcp = { version = "0.1", features = ["server", "transport-io"] }
rqrr = "0.9"
rxing = { version = "0.7", default-features = false }
schemars = "0.8"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
thiserror = "2"
tiny-skia = "0.11"
tokio = { version = "1", default-features = false, features = ["rt-multi-thread", "macros", "io-std", "sync"] }
toml = "0.8"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
url = "2"
usvg = "0.45"

# Acelera enormemente pruebas TDD de resvg/image/rxing manteniendo compilación incremental rápida
[profile.dev.package."*"]
opt-level = 2

[profile.release]
lto = "thin"
codegen-units = 1
strip = true
opt-level = 3
panic = "abort"
```

### Checklist Final de Invulnerabilidad (*Go-Live Gate*)

Antes de declarar `qr-forge` listo para operación autónoma por Agentes IA, los siguientes 10 controles deben pasar automáticamente en CI:

- [ ] **Cero `unsafe` y cero `unwrap()`** en código de producción (`cargo clippy --workspace --all-targets`).
- [ ] **Paridad Dual-Engine:** Matriz combinatoria de estilos, ojos, logos y marcos aprobada por `rqrr` + `rxing` en $1024\text{ px}$, $256\text{ px}$ y desenfoque $\sigma = 0.8\text{ px}$.
- [ ] **Separación de `<a href>` verificada:** El SVG estático renderiza sin advertencias en `resvg`, y el SVG interactivo final valida contra esquema XML con URL escapada y protocolo restringido.
- [ ] **Prueba de Logos Hostiles:** Logos `.svg` con `<script>`, referencias `https://`, `<foreignObject>` y entidades recursivas son saneados o rechazados de forma determinista sin fuga de memoria ni red.
- [ ] **Prueba de Decompression Bomb:** Imágenes PNG maliciosas de dimensiones extremas ($> 4096 \times 4096\text{ px}$) son abortadas antes de alocar el buffer de píxeles.
- [ ] **Fuga de Sandbox Bloqueada:** Intentos con `../`, rutas absolutas y enlaces simbólicos apuntando fuera de `--assets-dir` / `--output-dir` retornan `ERR_PATH_SANDBOX`.
- [ ] **Pureza de `stdout` en MCP:** Test de integración verifica que $100\text{ \%}$ de las líneas recibidas en `stdout` durante sesiones con errores y warnings son JSON-RPC 2.0 válidos.
- [ ] **Auto-corrección en 1 Turno:** Test end-to-end confirma que un error de contraste o logo excesivo retorna `CallToolResult::error` con `remediation` accionable (no crash de protocolo).
- [ ] **Reproducibilidad Cross-OS:** El hash SHA-256 del SVG generado con el perfil `default.toml` y `fontdb` local es idéntico en Linux y Windows.
- [ ] **Auditoría de Dependencias:** `cargo audit` y `cargo deny check` pasan con $0$ vulnerabilidades conocidas y $0$ dependencias dinámicas de sistema (`ldd` / `otool` limpios de Cairo/ImageMagick/OpenSSL innecesario).