#!/usr/bin/env python3
"""Local Quality Gate for qr-forge (hardened from rust-engineering-master)."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent


def run(cmd: list[str], env: dict[str, str] | None = None) -> tuple[bool, str]:
    merged_env = os.environ.copy()
    if env:
        merged_env.update(env)
    proc = subprocess.run(
        cmd,
        cwd=ROOT,
        env=merged_env,
        text=True,
        capture_output=True,
        check=False,
    )
    output = (proc.stdout or "") + (proc.stderr or "")
    return proc.returncode == 0, output.strip()


def static_scan() -> list[str]:
    violations: list[str] = []
    allow_no_reason = re.compile(r"#!?\[allow\((?![^)]*reason\s*=)")
    for rs_file in ROOT.glob("crates/*/src/**/*.rs"):
        text = rs_file.read_text(encoding="utf-8")
        rel = rs_file.relative_to(ROOT).as_posix()
        brace_depth = 0
        test_block_depth: int | None = None
        pending_cfg_test = False
        for lineno, line in enumerate(text.splitlines(), start=1):
            stripped = line.strip()
            if stripped.startswith("//"):
                continue
            if "#[cfg(test)]" in stripped:
                pending_cfg_test = True
            opens = line.count("{")
            closes = line.count("}")
            if pending_cfg_test and opens > 0:
                test_block_depth = brace_depth + 1
                pending_cfg_test = False
            brace_depth += opens - closes
            if test_block_depth is not None and brace_depth < test_block_depth:
                test_block_depth = None
                continue
            if test_block_depth is not None:
                continue

            if ".unwrap(" in stripped:
                violations.append(f"{rel}:{lineno}: forbidden .unwrap() in production code")
            if "println!(" in stripped and "mcp" in rel:
                violations.append(f"{rel}:{lineno}: forbidden println! in MCP module")
            if allow_no_reason.search(stripped):
                violations.append(f"{rel}:{lineno}: #[allow(...)] without reason= (use #[expect(..., reason = \"...\")])")
    return violations


def main() -> int:
    checks: list[tuple[str, bool, str]] = []

    ok, out = run(["cargo", "fmt", "--all", "--", "--check"])
    checks.append(("cargo fmt --check", ok, out))

    ok, out = run(
        ["cargo", "doc", "--workspace", "--no-deps"],
        env={"RUSTDOCFLAGS": "-D warnings"},
    )
    checks.append(("cargo doc -D warnings", ok, out))

    ok, out = run(
        ["cargo", "clippy", "--workspace", "--all-targets", "--all-features", "--keep-going"],
        env={"CARGO_BUILD_WARNINGS": "deny"},
    )
    checks.append(("cargo clippy (CARGO_BUILD_WARNINGS=deny)", ok, out))

    if shutil.which("cargo-nextest"):
        ok, out = run(["cargo", "nextest", "run", "--workspace", "--all-features"])
        checks.append(("cargo nextest run", ok, out))
    else:
        ok, out = run(["cargo", "test", "--workspace", "--all-features"])
        checks.append(("cargo test --workspace", ok, out))

    ok, out = run(["cargo", "test", "--doc", "--workspace"])
    checks.append(("cargo test --doc", ok, out))

    if shutil.which("cargo-deny"):
        ok, out = run(["cargo", "deny", "check"])
        checks.append(("cargo deny check", ok, out))

    violations = static_scan()
    checks.append(("static scan (unwrap/println-mcp/allow-reason)", len(violations) == 0, "\n".join(violations)))

    failed = 0
    for name, passed, details in checks:
        status = "PASS" if passed else "FAIL"
        print(f"[{status}] {name}")
        if not passed and details:
            print(details[:2000])
            failed += 1
        elif not passed:
            failed += 1

    print(f"\nAudit gate summary: {len(checks) - failed}/{len(checks)} passed")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
