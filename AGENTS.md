# AGENTS.md — `qr-forge` Engineering Contract

## Reglas Inmutables para Agentes IA

1. **Toolchain & Edition:** Rust `1.100.1` (`rust-toolchain.toml`), Edition `2024`, `resolver = "3"`, MSRV `1.95`.
2. **Verificar firmas reales antes de usar dependencias:** Antes de escribir código contra `rmcp`, `resvg`, `usvg`, `cap-std` o `schemars`, verificar la versión exacta en `Cargo.lock` e inspeccionar las firmas reales en `~/.cargo/registry/src/` o vía `cargo doc`. Nunca adivinar APIs de versiones anteriores (`rmcp < 2.0` está prohibido).
3. **Cero `unsafe`, cero `.unwrap()` en producción:** `#![forbid(unsafe_code)]`, `unwrap_used = "deny"`, `expect_used = "deny"`, `print_stdout = "deny"` en todo el workspace.
4. **Lints con `#[expect]`:** Usar `#[expect(lint, reason = "...")]` en lugar de `#[allow(...)]`.
5. **Typestate de Verificación Obligatorio:** Ninguna función puede escribir artefactos QR a disco sin recibir `qr_verify::VerifiedArtifacts` (constructor privado dentro de `qr-verify`).
6. **Pureza de `stdout`:** En modo MCP (`qr-forge mcp`) y `--json`, `stdout` es exclusivo para JSON-RPC 2.0 / JSON estructurado. Todo `tracing` escribe a `stderr`.
7. **Asincronía segura:** Todo renderizado (`resvg`), decodificación (`rqrr`/`rxing`) e I/O pesado en handlers async de `qr-app` debe despacharse vía `tokio::task::spawn_blocking` con `Semaphore`.
8. **Módulos y Diseño (`M-DESIGN-FOR-AI`):** Usar `foo.rs` + `foo/` (no `mod.rs`), ruta canónica única por ítem, sin glob re-exports (`use foo::*`), y mantener `qr-core` 100 % libre de I/O.
9. **Verificación antes de concluir:** Ejecutar `python scripts/audit_gate.py` y confirmar 100 % PASS.

---

## Directiva de Proactividad y Cero Conformismo

Cuando recibas una solicitud específica que no pueda cumplirse con el estado actual del repositorio o de las tools disponibles, **nunca debes aceptar pasivamente la limitación como un "no se puede"** sin antes evaluar técnicamente la viabilidad de implementar y adoptar la capacidad faltante para romper ese límite y cumplir el objetivo del usuario — respetando siempre las políticas de seguridad, arquitectura y gobernanza de este contrato (Reglas 1–9, sandbox `cap-std`, typestate `VerifiedArtifacts`, OWASP MCP06 y supply chain `deny.toml`).

Aplica obligatoriamente este **protocolo de acción en dos niveles**:

### Nivel 1 — Hot-Fix / Hot-Develop Inmediato (Cambios Mínimos sin Regresiones)
- **Cuándo aplica:** Resolver la brecha requiere un ajuste acotado, quirúrgico y seguro sin romper contratos públicos ni introducir nuevas dependencias (ej.: ampliar un parámetro o esquema existente en `QrOverrides`/TOML, corregir un bug o falso positivo, añadir un selector/adaptador ligero o habilitar una sub-acción en CLI/MCP).
- **Acción obligatoria:**
  1. Justificar brevemente el ajuste y confirmar que no vulnera ninguna regla inmutable.
  2. Implementar el cambio mínimo y sus pruebas correspondientes.
  3. Certificar el repositorio con `python scripts/audit_gate.py` (7/7 PASS) y compilación antes de cerrar la tarea.

### Nivel 2 — Evaluación Técnica y Propuesta de Adopción (Cambios Complejos o Arquitectónicos)
- **Cuándo aplica:** Cubrir el alcance requiere nuevas herramientas MCP, cambios de contrato público (`inputSchema`/`outputSchema`/exit codes), nuevas dependencias en `Cargo.toml`/`deny.toml` o modificaciones estructurales de arquitectura (ej.: `preview-bundle/v1 --watch`, transporte Streamable HTTP, target WASM).
- **Acción obligatoria:**
  1. **Abstenerse de improvisar** o introducir cambios estructurales sin aprobación.
  2. Auditar la viabilidad técnica real sobre el código y dependencias del repositorio.
  3. Presentar de inmediato un diagnóstico con **causa raíz**, **impacto** (seguridad, contratos, rendimiento y supply chain) y un **plan concreto de implementación y adopción** para aprobación del titular.
