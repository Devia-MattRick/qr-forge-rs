# Postura Autoritativa de Rust — `qr-forge`

| Dimensión | Estándar del Repositorio |
| :--- | :--- |
| **Toolchain fijada** | `1.100.1` (`rust-toolchain.toml`) |
| **Edition / Resolver** | `edition = "2024"`, `resolver = "3"` |
| **MSRV (Triple Agreement)** | `1.95` (`Cargo.toml`, `clippy.toml`, CI) |
| **Política `unsafe`** | `unsafe_code = "forbid"` en todo el workspace |
| **Runtime Async** | `tokio` (solo en `qr-app`); librerías 100 % síncronas |
| **Sandboxing FS** | `cap-std` (`Dir::open_ambient_dir`) + 2PC Staging (`tempfile` + `sync_all` + `persist`) |
| **SDK MCP / Schema** | `rmcp 3.15` (`stdio` JSON-RPC 2.0) + `schemars 1.2` (Draft 2020-12) |
| **Verificación Óptica** | Dual-Engine `rqrr 0.11` + `rxing 0.9` |
| **Feature Flags** | `--all-features` siempre válido (features estrictamente aditivas) |
| **Criptografía / Supply Chain** | Sin `ring`/`openssl-sys`/`chrono`/`async-std` (`deny.toml`) |
