//! Dual-emission intermediate vector scene (`to_static_svg` vs `to_interactive_svg`, ADR-008).

use std::fmt::Write as _;

use qr_core::url_policy::ValidatedHttpsUrl;

/// Structured SVG 2 intermediate model guaranteeing geometric parity between static and interactive outputs.
#[derive(Debug, Clone)]
pub struct VectorScene {
    /// Logical SVG canvas width.
    pub width: f64,
    /// Logical SVG canvas height.
    pub height: f64,
    /// Optional `<defs>` content (e.g. `<linearGradient>`).
    pub defs: String,
    /// Decorative outer frame layer.
    pub frame_layer: String,
    /// Quiet zone background rectangle.
    pub quiet_zone_layer: String,
    /// Styled QR data modules.
    pub qr_modules_layer: String,
    /// Styled QR finder eyes.
    pub qr_eyes_layer: String,
    /// Isolated sanitized center logo layer.
    pub logo_layer: String,
    /// Optional sanitized corner badge layer.
    pub corner_badge_layer: String,
    /// Parametric CTA banner and text layer.
    pub cta_layer: String,
    /// Optional diagnostic overlay layer (`--debug-overlay`).
    pub debug_overlay_layer: String,
    /// Optional validated HTTPS URL for SVG 2 `<a href>` wrapping.
    pub hyperlink: Option<ValidatedHttpsUrl>,
    /// Accessible title / aria-label.
    pub aria_label: String,
}

impl VectorScene {
    /// Emits the static SVG subset compatible with `usvg`/`resvg` (never includes `<a>`).
    pub fn to_static_svg(&self) -> String {
        self.serialize(false)
    }

    /// Emits the final interactive SVG 2 document (wraps visual layers in `<a href="...">` when enabled).
    pub fn to_interactive_svg(&self) -> String {
        self.serialize(self.hyperlink.is_some())
    }

    fn serialize(&self, interactive: bool) -> String {
        let mut svg = String::with_capacity(4096);
        let _ = write!(
            svg,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w:.2} {h:.2}" width="{w:.0}" height="{h:.0}" role="img" aria-label="{label}">"#,
            w = self.width,
            h = self.height,
            label = escape_xml(&self.aria_label),
        );
        svg.push('\n');

        if !self.defs.is_empty() {
            svg.push_str("  <defs>\n");
            svg.push_str(&self.defs);
            svg.push_str("  </defs>\n");
        }

        if interactive && let Some(url) = &self.hyperlink {
            let _ = writeln!(
                svg,
                r#"  <a href="{}" target="_blank" rel="noopener noreferrer">"#,
                escape_xml(url.as_str())
            );
        }

        for layer in [
            &self.frame_layer,
            &self.quiet_zone_layer,
            &self.qr_modules_layer,
            &self.qr_eyes_layer,
            &self.logo_layer,
            &self.corner_badge_layer,
            &self.cta_layer,
            &self.debug_overlay_layer,
        ] {
            if !layer.is_empty() {
                svg.push_str(layer);
            }
        }

        if interactive && self.hyperlink.is_some() {
            svg.push_str("  </a>\n");
        }

        svg.push_str("</svg>\n");
        svg
    }
}

/// Strict XML character escaping for attributes and text nodes (`&`, `<`, `>`, `"`, `'`).
pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
