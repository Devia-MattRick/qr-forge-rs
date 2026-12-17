//! `qr-forge` single binary entrypoint (CLI + MCP `stdio`).

use std::process::ExitCode;

use clap::Parser as _;
use qr_app::cli::{Cli, run_cli};

fn main() -> ExitCode {
    let cli = Cli::parse();
    run_cli(cli)
}
