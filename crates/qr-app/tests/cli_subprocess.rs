//! End-to-end CLI subprocess tests invoking the compiled `qr-forge` binary without setting `cwd`.
#![expect(
    clippy::too_many_lines,
    clippy::indexing_slicing,
    reason = "end-to-end CLI integration test suite"
)]

use std::path::PathBuf;
use std::process::Command;

fn resolve_cli_bin() -> PathBuf {
    if std::env::var("QR_FORGE_FORCE_INSTALLED").as_deref() == Ok("1") {
        PathBuf::from("qr-forge")
    } else {
        PathBuf::from(env!("CARGO_BIN_EXE_qr-forge"))
    }
}

#[expect(clippy::expect_used, reason = "test fixture path helper")]
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn cli_end_to_end_presets_describe_generate_overwrite_verify_and_batch() {
    let bin = resolve_cli_bin();
    let root = workspace_root();
    let brands = root.join("brands");
    let assets = root.join("assets");
    let out_dir = tempfile::tempdir().unwrap();

    // 1. --help returns 0
    let help = Command::new(&bin).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0));

    // 2. describe --json emits schema_version v1
    let desc = Command::new(&bin)
        .args(["describe", "--json"])
        .output()
        .unwrap();
    assert_eq!(desc.status.code(), Some(0));
    let desc_json: serde_json::Value = serde_json::from_slice(&desc.stdout).unwrap();
    assert_eq!(desc_json["schema_version"], "v1");
    assert_eq!(desc_json["mcp_tools"].as_array().unwrap().len(), 3);

    // 3. presets --json
    let presets = Command::new(&bin)
        .arg("--brands-dir")
        .arg(&brands)
        .arg("--assets-dir")
        .arg(&assets)
        .arg("--output-dir")
        .arg(out_dir.path())
        .args(["presets", "--json"])
        .output()
        .unwrap();
    assert_eq!(presets.status.code(), Some(0));
    let presets_json: serde_json::Value = serde_json::from_slice(&presets.stdout).unwrap();
    assert!(presets_json["brands"].as_array().unwrap().len() >= 2);

    // 4. generate --dry-run --json writes NO files
    let dry = Command::new(&bin)
        .arg("--brands-dir")
        .arg(&brands)
        .arg("--assets-dir")
        .arg(&assets)
        .arg("--output-dir")
        .arg(out_dir.path())
        .args([
            "generate",
            "--payload",
            "https://example.com/cli-dry",
            "--brand",
            "acme-corporate",
            "--out",
            "cli-demo",
            "--dry-run",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(dry.status.code(), Some(0));
    let dry_json: serde_json::Value = serde_json::from_slice(&dry.stdout).unwrap();
    assert_eq!(dry_json["dry_run"], true);
    assert!(!out_dir.path().join("cli-demo.svg").exists());

    // 5. generate --json writes svg + png
    let gen_out = Command::new(&bin)
        .arg("--brands-dir")
        .arg(&brands)
        .arg("--assets-dir")
        .arg(&assets)
        .arg("--output-dir")
        .arg(out_dir.path())
        .args([
            "generate",
            "--payload",
            "https://example.com/cli-live",
            "--brand",
            "acme-corporate",
            "--out",
            "cli-demo",
            "--format",
            "svg,png",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(gen_out.status.code(), Some(0));
    let gen_json: serde_json::Value = serde_json::from_slice(&gen_out.stdout).unwrap();
    assert_eq!(gen_json["status"], "ok");
    assert!(out_dir.path().join("cli-demo.svg").exists());
    assert!(out_dir.path().join("cli-demo.png").exists());

    // 6. Duplicate generate without --overwrite fails with exit 1 + ERR_FILE_EXISTS
    let dup = Command::new(&bin)
        .arg("--brands-dir")
        .arg(&brands)
        .arg("--assets-dir")
        .arg(&assets)
        .arg("--output-dir")
        .arg(out_dir.path())
        .args([
            "generate",
            "--payload",
            "https://example.com/cli-live",
            "--brand",
            "acme-corporate",
            "--out",
            "cli-demo",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(dup.status.code(), Some(1));
    let dup_json: serde_json::Value = serde_json::from_slice(&dup.stdout).unwrap();
    assert_eq!(dup_json["error"]["code"], "ERR_FILE_EXISTS");

    // 7. generate --overwrite succeeds
    let ovw = Command::new(&bin)
        .arg("--brands-dir")
        .arg(&brands)
        .arg("--assets-dir")
        .arg(&assets)
        .arg("--output-dir")
        .arg(out_dir.path())
        .args([
            "generate",
            "--payload",
            "https://example.com/cli-live",
            "--brand",
            "acme-corporate",
            "--out",
            "cli-demo",
            "--overwrite",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(ovw.status.code(), Some(0));

    // 8. verify --json
    let ver = Command::new(&bin)
        .arg("--brands-dir")
        .arg(&brands)
        .arg("--assets-dir")
        .arg(&assets)
        .arg("--output-dir")
        .arg(out_dir.path())
        .args([
            "verify",
            "--file",
            "cli-demo.png",
            "--expected",
            "https://example.com/cli-live",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(ver.status.code(), Some(0));
    let ver_json: serde_json::Value = serde_json::from_slice(&ver.stdout).unwrap();
    assert_eq!(ver_json["report"]["matches_expected"], true);

    // 9. batch --output ndjson with partial success -> exit code 3
    let batch_file = out_dir.path().join("jobs.jsonl");
    let batch_content = concat!(
        r#"{"payload":"https://example.com/b1","brand_id":"default","output_basename":"batch-1","formats":["png"]}"#,
        "\n",
        r#"{"payload":"javascript:alert(1)","brand_id":"default","output_basename":"batch-bad","formats":["png"]}"#,
        "\n",
        r#"{"payload":"https://example.com/b2","brand_id":"default","output_basename":"batch-2","formats":["svg"]}"#,
        "\n",
    );
    std::fs::write(&batch_file, batch_content).unwrap();

    let batch = Command::new(&bin)
        .arg("--brands-dir")
        .arg(&brands)
        .arg("--assets-dir")
        .arg(&assets)
        .arg("--output-dir")
        .arg(out_dir.path())
        .args(["--output", "ndjson", "batch", "--input"])
        .arg(&batch_file)
        .output()
        .unwrap();
    assert_eq!(batch.status.code(), Some(3), "partial batch must exit 3");
    let stdout_str = std::str::from_utf8(&batch.stdout).unwrap();
    let lines: Vec<serde_json::Value> = stdout_str
        .lines()
        .map(|l| serde_json::from_str(l).expect("every NDJSON line must be valid JSON"))
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines.iter().filter(|v| v["status"] == "ok").count(), 2);
    assert_eq!(lines.iter().filter(|v| v["status"] == "error").count(), 1);
}
