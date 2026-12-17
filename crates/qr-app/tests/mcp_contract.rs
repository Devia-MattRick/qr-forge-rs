//! End-to-end MCP JSON-RPC 2.0 contract tests over real `qr-forge mcp` `stdio` subprocess.
#![expect(
    clippy::too_many_lines,
    clippy::indexing_slicing,
    reason = "end-to-end MCP contract test suite"
)]

use std::io::{BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[expect(clippy::expect_used, reason = "test fixture path helper")]
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[expect(clippy::unwrap_used, reason = "MCP test RPC helper")]
fn send_rpc(
    stdin: &mut impl Write,
    reader: &mut impl std::io::BufRead,
    msg: &serde_json::Value,
) -> serde_json::Value {
    let line = serde_json::to_string(msg).unwrap();
    writeln!(stdin, "{line}").unwrap();
    stdin.flush().unwrap();

    let mut resp_line = String::new();
    let n = reader.read_line(&mut resp_line).unwrap();
    assert!(n > 0, "MCP server closed stdout unexpectedly");
    serde_json::from_str(&resp_line).unwrap_or_else(|e| {
        panic!(
            "stdout line was not valid JSON-RPC (stdout contamination!): {e}\nline={resp_line:?}"
        )
    })
}

#[test]
fn mcp_stdio_contract_tools_self_correction_and_stdout_purity() {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_qr-forge"));
    let root = workspace_root();
    let out_dir = tempfile::tempdir().unwrap();

    let mut child = Command::new(&bin)
        .arg("--brands-dir")
        .arg(root.join("brands"))
        .arg("--assets-dir")
        .arg(root.join("assets"))
        .arg("--output-dir")
        .arg(out_dir.path())
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn qr-forge mcp");

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    // 1. Initialize handshake (2025-11-25 / dual-era)
    let init = send_rpc(
        &mut stdin,
        &mut reader,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "qr-forge-test", "version": "1.0.0" }
            }
        }),
    );
    assert_eq!(init["id"], 1);
    assert!(init["result"]["capabilities"]["tools"].is_object());

    // Send notifications/initialized
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
    )
    .unwrap();
    stdin.flush().unwrap();

    // 2. tools/list -> sorted 3 tools, outputSchema, annotations, additionalProperties: false
    let list = send_rpc(
        &mut stdin,
        &mut reader,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list",
            "params": {}
        }),
    );
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 3);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, vec!["qr_generate", "qr_list_presets", "qr_verify"]);
    for t in tools {
        assert!(
            t["outputSchema"].is_object(),
            "missing outputSchema on {}",
            t["name"]
        );
        assert!(
            t["annotations"].is_object(),
            "missing annotations on {}",
            t["name"]
        );
        assert_eq!(t["inputSchema"]["additionalProperties"], false);
    }

    // 3. qr_list_presets
    let presets = send_rpc(
        &mut stdin,
        &mut reader,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "qr_list_presets", "arguments": {} }
        }),
    );
    assert_eq!(presets["result"]["isError"], false);
    assert!(presets["result"]["structuredContent"]["brands"].is_array());

    // 4. qr_generate with low contrast -> domain error (isError: true, NOT JSON-RPC error!)
    let bad_contrast = send_rpc(
        &mut stdin,
        &mut reader,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "qr_generate",
                "arguments": {
                    "payload": "https://example.com/mcp-test",
                    "brand_id": "default",
                    "output_basename": "mcp-qr",
                    "overrides": {
                        "foreground": "#CCCCCC",
                        "background": "#FFFFFF"
                    }
                }
            }
        }),
    );
    assert_eq!(bad_contrast["result"]["isError"], true);
    assert_eq!(
        bad_contrast["result"]["structuredContent"]["error"]["code"],
        "ERR_LOW_CONTRAST"
    );
    assert_ne!(
        bad_contrast["result"]["structuredContent"]["error"]["remediation"]
            .as_array()
            .unwrap()
            .as_slice(),
        &[] as &[serde_json::Value]
    );

    // 5. 1-turn self-correction: retry with dark foreground -> succeeds
    let ok_gen = send_rpc(
        &mut stdin,
        &mut reader,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "qr_generate",
                "arguments": {
                    "payload": "https://example.com/mcp-test",
                    "brand_id": "acme-corporate",
                    "output_basename": "mcp-qr",
                    "formats": ["svg", "png"]
                }
            }
        }),
    );
    assert_eq!(ok_gen["result"]["isError"], false);
    assert_eq!(ok_gen["result"]["structuredContent"]["status"], "ok");
    assert_eq!(
        ok_gen["result"]["structuredContent"]["metrics"]["verified_native"],
        true
    );
    assert!(out_dir.path().join("mcp-qr.svg").exists());
    assert!(out_dir.path().join("mcp-qr.png").exists());

    // 6. qr_verify returns structuredContent + OWASP MCP06 <untrusted_source_data> wrapper
    let ver = send_rpc(
        &mut stdin,
        &mut reader,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "qr_verify",
                "arguments": {
                    "file_path": "mcp-qr.png",
                    "expected_payload": "https://example.com/mcp-test"
                }
            }
        }),
    );
    assert_eq!(ver["result"]["isError"], false);
    assert_eq!(
        ver["result"]["structuredContent"]["report"]["matches_expected"],
        true
    );
    let text = ver["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("<untrusted_source_data "));

    // 7. Sandbox escape attempt blocked with ERR_PATH_SANDBOX
    let escape = send_rpc(
        &mut stdin,
        &mut reader,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "qr_verify",
                "arguments": { "file_path": "../Cargo.toml" }
            }
        }),
    );
    assert_eq!(escape["result"]["isError"], true);
    assert_eq!(
        escape["result"]["structuredContent"]["error"]["code"],
        "ERR_PATH_SANDBOX"
    );

    // Close stdin -> graceful EOF shutdown
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(
        status.success(),
        "MCP server should exit cleanly on stdin EOF"
    );
}
