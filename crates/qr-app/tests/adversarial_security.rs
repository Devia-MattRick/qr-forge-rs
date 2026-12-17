//! Adversarial security tests: hostile SVGs, decompression bombs, sandbox escapes, OWASP MCP06.

use std::path::PathBuf;

use qr_app::pipeline::{AppEngine, GenerateRequest, VerifyRequest};
use qr_app::sandbox::{SandboxEnv, validate_relative_subpath};
use qr_core::color::RgbColor;
use qr_core::spec::{BrandId, LogoContainerShape, QrOverrides, SafeBasename};
use qr_render::sanitizer::{AssetSanitizer, MAX_LOGO_FILE_BYTES, RawLogoAsset};

#[expect(clippy::expect_used, reason = "test fixture path helper")]
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn hostile_svg_logos_are_rejected_deterministically() {
    let sanitizer = AssetSanitizer::new();
    let hostile_svgs = [
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><script>alert(1)</script></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" onload="alert(1)"><rect width="64" height="64"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><foreignObject width="64" height="64"><div>x</div></foreignObject></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><image href="https://evil.example/track.png" width="64" height="64"/></svg>"#,
        r#"<!DOCTYPE lolz [<!ENTITY lol "lol">]><svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><text>&lol;</text></svg>"#,
    ];

    for (i, svg) in hostile_svgs.iter().enumerate() {
        let asset = RawLogoAsset {
            hint_name: format!("hostile-{i}.svg"),
            bytes: svg.as_bytes().to_vec(),
        };
        let err = sanitizer
            .sanitize(
                &asset,
                512,
                LogoContainerShape::Square,
                RgbColor::new(255, 255, 255),
            )
            .expect_err("hostile SVG must be rejected");
        assert_eq!(err.code(), "ERR_ASSET_UNSAFE");
    }
}

#[test]
fn oversized_logo_and_decompression_bomb_are_blocked() {
    let sanitizer = AssetSanitizer::new();

    // 1. Oversized raw file (> 5 MiB)
    let too_big = RawLogoAsset {
        hint_name: "huge.png".to_owned(),
        bytes: vec![0u8; MAX_LOGO_FILE_BYTES + 1],
    };
    let err = sanitizer
        .sanitize(
            &too_big,
            512,
            LogoContainerShape::None,
            RgbColor::new(255, 255, 255),
        )
        .expect_err("oversized file must fail");
    assert_eq!(err.code(), "ERR_ASSET_UNSAFE");

    // 2. Crafted PNG header declaring 8192x8192 (> 4096x4096 hard limit)
    let mut bomb = Vec::new();
    bomb.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    // IHDR length = 13
    bomb.extend_from_slice(&13u32.to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(b"IHDR");
    ihdr.extend_from_slice(&8192u32.to_be_bytes());
    ihdr.extend_from_slice(&8192u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    bomb.extend_from_slice(&ihdr);
    bomb.extend_from_slice(&0u32.to_be_bytes()); // dummy CRC (image crate checks header/limits)
    let bomb_asset = RawLogoAsset {
        hint_name: "bomb.png".to_owned(),
        bytes: bomb,
    };
    let err = sanitizer
        .sanitize(
            &bomb_asset,
            512,
            LogoContainerShape::None,
            RgbColor::new(255, 255, 255),
        )
        .expect_err("decompression bomb must fail");
    assert_eq!(err.code(), "ERR_ASSET_UNSAFE");
}

#[test]
fn sandbox_blocks_traversal_absolute_paths_and_leaks_no_host_root() {
    for bad in [
        "../secret.png",
        "logos/../../etc/passwd",
        "/etc/passwd",
        "\\Windows\\win.ini",
        "C:\\Windows\\win.ini",
        "-rf",
        "logos/-flag.svg",
        "logos/bad\0.svg",
        "logos/bad\n.svg",
    ] {
        let err = validate_relative_subpath(bad).expect_err("path must be blocked");
        assert_eq!(err.code(), "ERR_PATH_SANDBOX");
    }

    let root = workspace_root();
    let out_dir = tempfile::tempdir().unwrap();
    let sandbox =
        SandboxEnv::open(&root.join("brands"), &root.join("assets"), out_dir.path()).unwrap();
    let engine = AppEngine::new(sandbox);

    let err = engine
        .verify(&VerifyRequest {
            file_path: "../Cargo.toml".to_owned(),
            expected_payload: None,
        })
        .expect_err("traversal in verify must fail");
    assert_eq!(err.code(), "ERR_PATH_SANDBOX");
    let env_json = serde_json::to_string(&err.to_envelope()).unwrap();
    let host_root_str = out_dir.path().to_string_lossy();
    assert!(
        !env_json.contains(host_root_str.as_ref()),
        "error message must never leak host sandbox root path"
    );

    // Also test logo_path traversal via qr_generate
    let gen_err = engine
        .generate(&GenerateRequest {
            payload: "https://example.com".to_owned(),
            brand_id: BrandId::parse("default").unwrap(),
            output_basename: SafeBasename::parse("safe-name").unwrap(),
            formats: None,
            overrides: Some(QrOverrides {
                logo_path: Some("../Cargo.toml".to_owned()),
                ..QrOverrides::default()
            }),
            overwrite: Some(false),
            dry_run: Some(false),
            include_preview: Some(false),
            debug_overlay: Some(false),
        })
        .expect_err("logo traversal must fail");
    assert_eq!(gen_err.code(), "ERR_PATH_SANDBOX");
}
