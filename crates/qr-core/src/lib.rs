//! Pure deterministic QR core domain, invariants, and semantic matrix classifier.
//!
//! This crate performs zero disk or network I/O and is designed for both native and WebAssembly targets.

pub mod color;
pub mod error;
pub mod knockout;
pub mod matrix;
pub mod spec;
pub mod url_policy;
