//! Combinatorial dual-engine optical stress tests, magic bytes, parity, and SHA-256 determinism.
#![expect(clippy::indexing_slicing, reason = "integration test suite")]

use std::path::PathBuf;

use qr_app::pipeline::{AppEngine, GenerateRequest};
use qr_app::sandbox::SandboxEnv;
use qr_core::spec::{
    BrandId, FrameTemplate, ModuleStyle, OutputFormat, QrOverrides, SafeBasename, VerifyProfile,
};

#[expect(clippy::expect_used, reason = "test fixture path helper")]
fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

#[test]
fn optical_matrix_passes_dual_engine_across_styles_frames_and_logos() {
    let root = workspace_root();
    let out_dir = tempfile::tempdir().expect("tempdir");
    let sandbox = SandboxEnv::open(&root.join("brands"), &root.join("assets"), out_dir.path())
        .expect("open sandbox");
    let engine = AppEngine::new(sandbox);

    let styles = [
        (ModuleStyle::Square, VerifyProfile::Strict),
        (ModuleStyle::Rounded, VerifyProfile::Strict),
        (ModuleStyle::Fluid, VerifyProfile::Strict),
        (ModuleStyle::Dots, VerifyProfile::BrandedTolerant),
    ];
    let frames = [
        FrameTemplate::None,
        FrameTemplate::MinimalBorder,
        FrameTemplate::CardBottomCta,
        FrameTemplate::BadgeTopCta,
    ];
    let logos = [
        ("svg", "logos/acme-mark.svg"),
        ("png", "logos/acme-mark.png"),
    ];

    let mut case_idx = 0usize;
    for (style, verify_profile) in styles {
        for frame in frames {
            let (logo_tag, logo_path) = logos[case_idx % logos.len()];
            case_idx += 1;

            let basename = format!("matrix-{case_idx}-{logo_tag}");
            let req = GenerateRequest {
                payload: format!("https://example.com/matrix/{case_idx}"),
                brand_id: BrandId::parse("acme-corporate").unwrap(),
                output_basename: SafeBasename::parse(&basename).unwrap(),
                formats: Some(vec![
                    OutputFormat::Svg,
                    OutputFormat::Png,
                    OutputFormat::Webp,
                ]),
                overrides: Some(QrOverrides {
                    module_style: Some(style),
                    frame_template: Some(frame),
                    logo_path: Some(logo_path.to_owned()),
                    verify_profile: Some(verify_profile),
                    ..QrOverrides::default()
                }),
                overwrite: Some(true),
                dry_run: Some(false),
                include_preview: Some(false),
                debug_overlay: Some(false),
            };

            let resp = engine.generate(&req).unwrap_or_else(|e| {
                panic!("matrix case {basename} ({style:?}, {frame:?}) failed: {e}")
            });
            assert_eq!(resp.status, "ok");
            assert!(resp.metrics.verified_native);
            assert!(resp.metrics.verified_downscaled_256px);
            assert!(resp.metrics.verified_stress);

            // Check real magic bytes on disk
            let svg_bytes = std::fs::read(out_dir.path().join(format!("{basename}.svg"))).unwrap();
            let svg_str = std::str::from_utf8(&svg_bytes).unwrap();
            assert!(svg_str.starts_with("<svg "));
            assert!(svg_str.contains("<a href=\"https://example.com/matrix/"));

            let png_bytes = std::fs::read(out_dir.path().join(format!("{basename}.png"))).unwrap();
            assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

            let webp_bytes =
                std::fs::read(out_dir.path().join(format!("{basename}.webp"))).unwrap();
            assert!(
                webp_bytes.starts_with(b"RIFF")
                    && webp_bytes.get(8..12) == Some(b"WEBP".as_slice())
            );
        }
    }
}

#[test]
fn svg_output_is_bit_for_bit_reproducible_and_debug_overlay_renders() {
    let root = workspace_root();
    let out_a = tempfile::tempdir().unwrap();
    let out_b = tempfile::tempdir().unwrap();

    let engine_a = AppEngine::new(
        SandboxEnv::open(&root.join("brands"), &root.join("assets"), out_a.path()).unwrap(),
    );
    let engine_b = AppEngine::new(
        SandboxEnv::open(&root.join("brands"), &root.join("assets"), out_b.path()).unwrap(),
    );

    let req = GenerateRequest {
        payload: "https://example.com/deterministic".to_owned(),
        brand_id: BrandId::parse("acme-corporate").unwrap(),
        output_basename: SafeBasename::parse("det").unwrap(),
        formats: Some(vec![OutputFormat::Svg]),
        overrides: None,
        overwrite: Some(false),
        dry_run: Some(false),
        include_preview: Some(false),
        debug_overlay: Some(false),
    };

    engine_a.generate(&req).unwrap();
    engine_b.generate(&req).unwrap();

    let bytes_a = std::fs::read(out_a.path().join("det.svg")).unwrap();
    let bytes_b = std::fs::read(out_b.path().join("det.svg")).unwrap();
    assert_eq!(bytes_a, bytes_b, "SVG output must be bit-for-bit identical");

    // Debug overlay mode
    let mut debug_req = req;
    debug_req.output_basename = SafeBasename::parse("det-debug").unwrap();
    debug_req.debug_overlay = Some(true);
    debug_req.overrides = Some(QrOverrides {
        verify_profile: Some(VerifyProfile::BrandedTolerant),
        ..QrOverrides::default()
    });
    engine_a.generate(&debug_req).unwrap();
    let debug_svg = std::fs::read_to_string(out_a.path().join("det-debug.svg")).unwrap();
    assert!(debug_svg.contains("id=\"debug-overlay-layer\""));
}
