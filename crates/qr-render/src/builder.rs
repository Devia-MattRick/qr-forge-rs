//! Builds a `VectorScene` from a `ValidatedSpec`, `EncodedLayout`, and optional `SanitizedLogo`.

use std::fmt::Write as _;

use qr_core::color::OPTIMAL_CONTRAST_RATIO;
use qr_core::knockout::EncodedLayout;
use qr_core::matrix::{AnnotatedMatrix, ModuleRole};
use qr_core::spec::{EyeInnerStyle, EyeOuterStyle, FrameTemplate, ModuleStyle, ValidatedSpec};

use crate::sanitizer::SanitizedLogo;
use crate::scene::{VectorScene, escape_xml};

/// Reference canvas width for logical SVG coordinates.
const CANVAS_W: f64 = 1024.0;

/// Constructs a deterministic `VectorScene` from the validated specification and encoded matrix.
pub fn build_scene(
    spec: &ValidatedSpec,
    layout: &EncodedLayout,
    logo: Option<&SanitizedLogo>,
    corner_badge: Option<&SanitizedLogo>,
    debug_overlay: bool,
    font_family: &str,
) -> VectorScene {
    let matrix = &layout.matrix;
    let quiet = usize::from(spec.geometry.quiet_zone_modules);
    let logical_modules = matrix.size() + 2 * quiet;

    // Frame geometry layout
    let (canvas_w, canvas_h, qr_box_x, qr_box_y, qr_box_size, cta_band) =
        compute_frame_layout(spec.frame.template);

    let mod_px = qr_box_size / logical_modules as f64;
    let matrix_origin_x = qr_box_x + quiet as f64 * mod_px;
    let matrix_origin_y = qr_box_y + quiet as f64 * mod_px;

    let (defs, fg_fill) = build_defs_and_fill(spec);
    let frame_layer = build_frame_layer(spec, canvas_w, canvas_h);
    let quiet_zone_layer = build_quiet_zone_layer(spec, qr_box_x, qr_box_y, qr_box_size);
    let qr_modules_layer = build_modules_layer(
        spec,
        layout,
        matrix_origin_x,
        matrix_origin_y,
        mod_px,
        &fg_fill,
    );
    let qr_eyes_layer = build_eyes_layer(
        spec,
        matrix,
        matrix_origin_x,
        matrix_origin_y,
        mod_px,
        &fg_fill,
    );
    let logo_layer = build_logo_layer(layout, logo, matrix_origin_x, matrix_origin_y, mod_px);
    let corner_badge_layer = build_corner_badge_layer(spec, corner_badge, canvas_w, canvas_h);
    let cta_layer = build_cta_layer(spec, cta_band, font_family);
    let debug_overlay_layer = if debug_overlay {
        build_debug_overlay(
            spec,
            layout,
            qr_box_x,
            qr_box_y,
            qr_box_size,
            matrix_origin_x,
            matrix_origin_y,
            mod_px,
            font_family,
        )
    } else {
        String::new()
    };

    let hyperlink = if spec.embed_hyperlink {
        spec.payload.hyperlink().cloned()
    } else {
        None
    };

    VectorScene {
        width: canvas_w,
        height: canvas_h,
        defs,
        frame_layer,
        quiet_zone_layer,
        qr_modules_layer,
        qr_eyes_layer,
        logo_layer,
        corner_badge_layer,
        cta_layer,
        debug_overlay_layer,
        hyperlink,
        aria_label: format!("QR code for {}", spec.payload.as_str()),
    }
}

#[derive(Debug, Clone, Copy)]
struct CtaBand {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
}

fn compute_frame_layout(template: FrameTemplate) -> (f64, f64, f64, f64, f64, Option<CtaBand>) {
    match template {
        FrameTemplate::None => (CANVAS_W, CANVAS_W, 0.0, 0.0, CANVAS_W, None),
        FrameTemplate::MinimalBorder => {
            let pad = 48.0;
            (CANVAS_W, CANVAS_W, pad, pad, CANVAS_W - 2.0 * pad, None)
        }
        FrameTemplate::CardBottomCta => {
            let pad = 48.0;
            let qr_size = CANVAS_W - 2.0 * pad;
            let cta_h = 128.0;
            let gap = 28.0;
            let total_h = pad + qr_size + gap + cta_h + pad;
            let band = CtaBand {
                x: pad,
                y: pad + qr_size + gap,
                width: qr_size,
                height: cta_h,
                radius: 24.0,
            };
            (CANVAS_W, total_h, pad, pad, qr_size, Some(band))
        }
        FrameTemplate::BadgeTopCta => {
            let pad = 48.0;
            let qr_size = CANVAS_W - 2.0 * pad;
            let cta_h = 128.0;
            let gap = 28.0;
            let total_h = pad + cta_h + gap + qr_size + pad;
            let band = CtaBand {
                x: pad,
                y: pad,
                width: qr_size,
                height: cta_h,
                radius: 24.0,
            };
            (
                CANVAS_W,
                total_h,
                pad,
                pad + cta_h + gap,
                qr_size,
                Some(band),
            )
        }
    }
}

fn build_defs_and_fill(spec: &ValidatedSpec) -> (String, String) {
    if let Some(end_color) = spec.palette.foreground_gradient_end {
        let rad = spec.palette.gradient_angle_deg.to_radians();
        let x2 = 0.5 + 0.5 * rad.cos();
        let y2 = 0.5 + 0.5 * rad.sin();
        let x1 = 1.0 - x2;
        let y1 = 1.0 - y2;
        let defs = format!(
            "    <linearGradient id=\"qr-fg-grad\" x1=\"{x1:.4}\" y1=\"{y1:.4}\" x2=\"{x2:.4}\" y2=\"{y2:.4}\">\n\
             \x20     <stop offset=\"0%\" stop-color=\"{}\"/>\n\
             \x20     <stop offset=\"100%\" stop-color=\"{}\"/>\n\
             \x20   </linearGradient>\n",
            spec.palette.foreground.to_hex(),
            end_color.to_hex()
        );
        (defs, "url(#qr-fg-grad)".to_owned())
    } else {
        (String::new(), spec.palette.foreground.to_hex())
    }
}

fn build_frame_layer(spec: &ValidatedSpec, canvas_w: f64, canvas_h: f64) -> String {
    if spec.frame.template == FrameTemplate::None {
        return String::new();
    }
    let rx = f64::from(spec.frame.corner_radius_px.min(96));
    let bg = spec.palette.background.to_hex();
    let border = spec.frame.border_color.to_hex();
    format!(
        "  <g id=\"frame-layer\">\n\
         \x20   <rect x=\"6\" y=\"6\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{rx:.2}\" fill=\"{bg}\" stroke=\"{border}\" stroke-width=\"12\"/>\n\
         \x20 </g>\n",
        canvas_w - 12.0,
        canvas_h - 12.0
    )
}

fn build_quiet_zone_layer(spec: &ValidatedSpec, qr_x: f64, qr_y: f64, qr_size: f64) -> String {
    let bg = spec.palette.background.to_hex();
    format!(
        "  <g id=\"quiet-zone-layer\">\n\
         \x20   <rect x=\"{qr_x:.2}\" y=\"{qr_y:.2}\" width=\"{qr_size:.2}\" height=\"{qr_size:.2}\" fill=\"{bg}\"/>\n\
         \x20 </g>\n"
    )
}

fn is_rendered_module(
    matrix: &AnnotatedMatrix,
    layout: &EncodedLayout,
    x: usize,
    y: usize,
) -> bool {
    if !matrix.is_dark(x, y) {
        return false;
    }
    if matrix.role(x, y) == ModuleRole::Finder {
        return false;
    }
    if let Some(kbox) = layout.knockout
        && kbox.contains(x, y)
    {
        return false;
    }
    true
}

fn build_modules_layer(
    spec: &ValidatedSpec,
    layout: &EncodedLayout,
    origin_x: f64,
    origin_y: f64,
    mod_px: f64,
    fg_fill: &str,
) -> String {
    let matrix = &layout.matrix;
    let size = matrix.size();
    let mut path_data = String::with_capacity(size * size * 12);

    for y in 0..size {
        for x in 0..size {
            if !is_rendered_module(matrix, layout, x, y) {
                continue;
            }
            let px = origin_x + x as f64 * mod_px;
            let py = origin_y + y as f64 * mod_px;

            match spec.geometry.module_style {
                ModuleStyle::Square => {
                    append_rect_path(&mut path_data, px, py, mod_px, mod_px);
                }
                ModuleStyle::Dots => {
                    let r = mod_px * 0.44;
                    let cx = px + mod_px * 0.5;
                    let cy = py + mod_px * 0.5;
                    append_circle_path(&mut path_data, cx, cy, r);
                }
                ModuleStyle::Rounded => {
                    let r = mod_px * spec.geometry.module_radius_ratio.clamp(0.0, 0.5);
                    append_rounded_rect_path(&mut path_data, px, py, mod_px, mod_px, r, r, r, r);
                }
                ModuleStyle::Fluid => {
                    let up = y > 0 && is_rendered_module(matrix, layout, x, y - 1);
                    let down = y + 1 < size && is_rendered_module(matrix, layout, x, y + 1);
                    let left = x > 0 && is_rendered_module(matrix, layout, x - 1, y);
                    let right = x + 1 < size && is_rendered_module(matrix, layout, x + 1, y);
                    let r = mod_px * 0.42;
                    let tl = if !up && !left { r } else { 0.0 };
                    let tr = if !up && !right { r } else { 0.0 };
                    let br = if !down && !right { r } else { 0.0 };
                    let bl = if !down && !left { r } else { 0.0 };
                    append_rounded_rect_path(
                        &mut path_data,
                        px,
                        py,
                        mod_px,
                        mod_px,
                        tl,
                        tr,
                        br,
                        bl,
                    );
                }
            }
        }
    }

    format!(
        "  <g id=\"qr-modules-layer\">\n    <path d=\"{path_data}\" fill=\"{fg_fill}\"/>\n  </g>\n"
    )
}

fn build_eyes_layer(
    spec: &ValidatedSpec,
    matrix: &AnnotatedMatrix,
    origin_x: f64,
    origin_y: f64,
    mod_px: f64,
    fg_fill: &str,
) -> String {
    let outer_fill = spec
        .palette
        .eye_outer_color
        .map_or_else(|| fg_fill.to_owned(), qr_core::color::RgbColor::to_hex);
    let inner_fill = spec
        .palette
        .eye_inner_color
        .map_or_else(|| fg_fill.to_owned(), qr_core::color::RgbColor::to_hex);
    let bg_fill = spec.palette.background.to_hex();

    let mut out = String::from("  <g id=\"qr-eyes-layer\">\n");
    for (fx, fy) in matrix.finder_origins() {
        let x = origin_x + fx as f64 * mod_px;
        let y = origin_y + fy as f64 * mod_px;
        let outer_w = 7.0 * mod_px;
        let hole_x = x + mod_px;
        let hole_y = y + mod_px;
        let hole_w = 5.0 * mod_px;

        // Outer 7×7 ring + 5×5 background cutout
        match spec.geometry.eye_outer_style {
            EyeOuterStyle::Square => {
                let _ = writeln!(
                    out,
                    "    <rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{outer_w:.2}\" height=\"{outer_w:.2}\" fill=\"{outer_fill}\"/>"
                );
                let _ = writeln!(
                    out,
                    "    <rect x=\"{hole_x:.2}\" y=\"{hole_y:.2}\" width=\"{hole_w:.2}\" height=\"{hole_w:.2}\" fill=\"{bg_fill}\"/>"
                );
            }
            EyeOuterStyle::Rounded => {
                let rx_out = 0.9 * mod_px;
                let rx_in = 0.55 * mod_px;
                let _ = writeln!(
                    out,
                    "    <rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{outer_w:.2}\" height=\"{outer_w:.2}\" rx=\"{rx_out:.2}\" fill=\"{outer_fill}\"/>"
                );
                let _ = writeln!(
                    out,
                    "    <rect x=\"{hole_x:.2}\" y=\"{hole_y:.2}\" width=\"{hole_w:.2}\" height=\"{hole_w:.2}\" rx=\"{rx_in:.2}\" fill=\"{bg_fill}\"/>"
                );
            }
            EyeOuterStyle::Circle => {
                let cx = x + 3.5 * mod_px;
                let cy = y + 3.5 * mod_px;
                let r_out = 3.5 * mod_px;
                let r_in = 2.5 * mod_px;
                let _ = writeln!(
                    out,
                    "    <circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"{r_out:.2}\" fill=\"{outer_fill}\"/>"
                );
                let _ = writeln!(
                    out,
                    "    <circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"{r_in:.2}\" fill=\"{bg_fill}\"/>"
                );
            }
        }

        // Inner 3×3 core
        let ix = x + 2.0 * mod_px;
        let iy = y + 2.0 * mod_px;
        let iw = 3.0 * mod_px;
        let cx = x + 3.5 * mod_px;
        let cy = y + 3.5 * mod_px;
        match spec.geometry.eye_inner_style {
            EyeInnerStyle::Square => {
                let _ = writeln!(
                    out,
                    "    <rect x=\"{ix:.2}\" y=\"{iy:.2}\" width=\"{iw:.2}\" height=\"{iw:.2}\" fill=\"{inner_fill}\"/>"
                );
            }
            EyeInnerStyle::Dot => {
                let r = 1.5 * mod_px;
                let _ = writeln!(
                    out,
                    "    <circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"{r:.2}\" fill=\"{inner_fill}\"/>"
                );
            }
            EyeInnerStyle::Diamond => {
                let half = 1.65 * mod_px;
                let _ = writeln!(
                    out,
                    "    <polygon points=\"{cx:.2},{:.2} {:.2},{cy:.2} {cx:.2},{:.2} {:.2},{cy:.2}\" fill=\"{inner_fill}\"/>",
                    cy - half,
                    cx + half,
                    cy + half,
                    cx - half
                );
            }
        }
    }
    out.push_str("  </g>\n");
    out
}

fn build_logo_layer(
    layout: &EncodedLayout,
    logo: Option<&SanitizedLogo>,
    origin_x: f64,
    origin_y: f64,
    mod_px: f64,
) -> String {
    let (Some(kbox), Some(sanitized)) = (layout.knockout, logo) else {
        return String::new();
    };

    let pad = kbox.padding_modules as f64 * 0.5;
    let lx = origin_x + (kbox.x as f64 + pad) * mod_px;
    let ly = origin_y + (kbox.y as f64 + pad) * mod_px;
    let lw = (kbox.width as f64 - 2.0 * pad).max(1.0) * mod_px;
    let lh = (kbox.height as f64 - 2.0 * pad).max(1.0) * mod_px;

    format!(
        "  <g id=\"logo-layer\">\n\
         \x20   <image x=\"{lx:.2}\" y=\"{ly:.2}\" width=\"{lw:.2}\" height=\"{lh:.2}\" href=\"{}\" preserveAspectRatio=\"xMidYMid meet\"/>\n\
         \x20 </g>\n",
        sanitized.data_uri
    )
}

fn build_corner_badge_layer(
    spec: &ValidatedSpec,
    badge: Option<&SanitizedLogo>,
    canvas_w: f64,
    canvas_h: f64,
) -> String {
    let Some(sanitized) = badge else {
        return String::new();
    };
    let size = f64::from(spec.frame.corner_badge_size_px.clamp(64, 180));
    let margin = 20.0;
    let bx = canvas_w - size - margin;
    let by = canvas_h - size - margin;
    let cx = bx + size * 0.5;
    let cy = by + size * 0.5;
    let ring_r = size * 0.5 + 6.0;
    let bg = spec.frame.corner_badge_bg.to_hex();
    let border = spec.frame.border_color.to_hex();
    let inset = 8.0;
    let img_x = bx + inset;
    let img_y = by + inset;
    let img_size = (size - 2.0 * inset).max(16.0);

    format!(
        "  <g id=\"corner-badge-layer\">\n\
         \x20   <circle cx=\"{cx:.2}\" cy=\"{cy:.2}\" r=\"{ring_r:.2}\" fill=\"{bg}\" stroke=\"{border}\" stroke-width=\"6\"/>\n\
         \x20   <image x=\"{img_x:.2}\" y=\"{img_y:.2}\" width=\"{img_size:.2}\" height=\"{img_size:.2}\" href=\"{}\" preserveAspectRatio=\"xMidYMid meet\"/>\n\
         \x20 </g>\n",
        sanitized.data_uri
    )
}

fn build_cta_layer(spec: &ValidatedSpec, band: Option<CtaBand>, font_family: &str) -> String {
    let Some(b) = band else {
        return String::new();
    };
    if spec.cta_text.trim().is_empty() {
        return String::new();
    }

    let bg = spec.frame.cta_bg_color.to_hex();
    let fg = spec.frame.cta_text_color.to_hex();
    let cx = b.x + b.width * 0.5;
    let cy = b.y + b.height * 0.5 + 16.0;
    let text_len = spec.cta_text.chars().count().max(1);
    let font_size = (52.0_f64)
        .min((b.width * 0.78) / (text_len as f64 * 0.62))
        .max(24.0);

    format!(
        "  <g id=\"cta-layer\">\n\
         \x20   <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" rx=\"{:.2}\" fill=\"{bg}\"/>\n\
         \x20   <text x=\"{cx:.2}\" y=\"{cy:.2}\" text-anchor=\"middle\" font-family=\"{}\" font-size=\"{font_size:.1}\" font-weight=\"600\" fill=\"{fg}\">{}</text>\n\
         \x20 </g>\n",
        b.x,
        b.y,
        b.width,
        b.height,
        b.radius,
        escape_xml(font_family),
        escape_xml(&spec.cta_text)
    )
}

#[expect(
    clippy::too_many_arguments,
    reason = "diagnostic overlay aggregates all computed geometric bounds"
)]
fn build_debug_overlay(
    spec: &ValidatedSpec,
    layout: &EncodedLayout,
    qr_x: f64,
    qr_y: f64,
    qr_size: f64,
    origin_x: f64,
    origin_y: f64,
    mod_px: f64,
    font_family: &str,
) -> String {
    let matrix = &layout.matrix;
    let size = matrix.size();
    let mut out = String::from("  <g id=\"debug-overlay-layer\" opacity=\"0.38\">\n");

    // Green: Quiet Zone frame
    let q_thickness = f64::from(spec.geometry.quiet_zone_modules) * mod_px;
    let _ = writeln!(
        out,
        "    <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"#22C55E\" stroke-width=\"{q_thickness:.2}\"/>",
        qr_x + q_thickness * 0.5,
        qr_y + q_thickness * 0.5,
        qr_size - q_thickness,
        qr_size - q_thickness
    );

    // Blue: Structural patterns
    let mut structural_path = String::new();
    for y in 0..size {
        for x in 0..size {
            if matrix.role(x, y).is_structural() {
                append_rect_path(
                    &mut structural_path,
                    origin_x + x as f64 * mod_px,
                    origin_y + y as f64 * mod_px,
                    mod_px,
                    mod_px,
                );
            }
        }
    }
    let _ = writeln!(out, "    <path d=\"{structural_path}\" fill=\"#3B82F6\"/>");

    // Red: Knockout box + area percentage
    if let Some(kbox) = layout.knockout {
        let kx = origin_x + kbox.x as f64 * mod_px;
        let ky = origin_y + kbox.y as f64 * mod_px;
        let kw = kbox.width as f64 * mod_px;
        let kh = kbox.height as f64 * mod_px;
        let _ = writeln!(
            out,
            "    <rect x=\"{kx:.2}\" y=\"{ky:.2}\" width=\"{kw:.2}\" height=\"{kh:.2}\" fill=\"#EF4444\" stroke=\"#991B1B\" stroke-width=\"3\"/>"
        );
        let _ = writeln!(
            out,
            "    <text x=\"{:.2}\" y=\"{:.2}\" text-anchor=\"middle\" font-family=\"{}\" font-size=\"22\" fill=\"#FFFFFF\" opacity=\"1.0\">R={:.1}%</text>",
            kx + kw * 0.5,
            ky + kh * 0.5 + 8.0,
            escape_xml(font_family),
            layout.logo_area_ratio * 100.0
        );
    }

    // Yellow: Marginal contrast warning banner (4.5 <= C < 7.0)
    if spec.min_contrast_ratio < OPTIMAL_CONTRAST_RATIO {
        let _ = writeln!(
            out,
            "    <rect x=\"{qr_x:.2}\" y=\"{qr_y:.2}\" width=\"{qr_size:.2}\" height=\"36\" fill=\"#EAB308\"/>"
        );
    }

    out.push_str("  </g>\n");
    out
}

fn append_rect_path(out: &mut String, x: f64, y: f64, w: f64, h: f64) {
    let _ = write!(out, "M{x:.2},{y:.2}h{w:.2}v{h:.2}h-{w:.2}z");
}

fn append_circle_path(out: &mut String, cx: f64, cy: f64, r: f64) {
    let _ = write!(
        out,
        "M{:.2},{cy:.2}a{r:.2},{r:.2} 0 1,0 {:.2},0a{r:.2},{r:.2} 0 1,0 -{:.2},0z",
        cx - r,
        2.0 * r,
        2.0 * r
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "four independent corner radii for fluid module adjacency"
)]
fn append_rounded_rect_path(
    out: &mut String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    tl: f64,
    tr: f64,
    br: f64,
    bl: f64,
) {
    let x1 = x + w;
    let y1 = y + h;
    let _ = write!(out, "M{:.2},{y:.2}", x + tl);
    let _ = write!(out, "L{:.2},{y:.2}", x1 - tr);
    if tr > 0.0 {
        let _ = write!(out, "Q{x1:.2},{y:.2} {x1:.2},{:.2}", y + tr);
    }
    let _ = write!(out, "L{x1:.2},{:.2}", y1 - br);
    if br > 0.0 {
        let _ = write!(out, "Q{x1:.2},{y1:.2} {:.2},{y1:.2}", x1 - br);
    }
    let _ = write!(out, "L{:.2},{y1:.2}", x + bl);
    if bl > 0.0 {
        let _ = write!(out, "Q{x:.2},{y1:.2} {x:.2},{:.2}", y1 - bl);
    }
    let _ = write!(out, "L{x:.2},{:.2}", y + tl);
    if tl > 0.0 {
        let _ = write!(out, "Q{x:.2},{y:.2} {:.2},{y:.2}", x + tl);
    }
    out.push('z');
}
