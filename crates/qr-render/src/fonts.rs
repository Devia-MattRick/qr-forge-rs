//! Deterministic in-memory font database (never loads OS system fonts).

use std::sync::Arc;

use resvg::usvg::{FontdbResolver, fontdb};

/// Embedded fallback Open Source font (`Inter`, OFL) ensuring cross-OS determinism.
const EMBEDDED_INTER_TTF: &[u8] = include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf");

/// Immutable shared font registry initialized once at startup.
#[derive(Clone)]
pub struct FontRegistry {
    db: Arc<fontdb::Database>,
    default_family: String,
}

impl std::fmt::Debug for FontRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontRegistry")
            .field("default_family", &self.default_family)
            .field("face_count", &self.db.len())
            .finish()
    }
}

impl FontRegistry {
    /// Creates a `FontRegistry` with the embedded Open Source fallback font and optional extra font bytes.
    ///
    /// Never invokes `load_system_fonts()` so typography is 100 % identical across Linux, macOS, and Windows.
    pub fn new(extra_fonts: Vec<Vec<u8>>) -> Self {
        let mut db = fontdb::Database::new();
        db.load_font_data(EMBEDDED_INTER_TTF.to_vec());
        for font_bytes in extra_fonts {
            db.load_font_data(font_bytes);
        }

        let default_family = db
            .faces()
            .next()
            .and_then(|face| face.families.first().map(|(name, _)| name.clone()))
            .unwrap_or_else(|| "Inter".to_owned());

        db.set_sans_serif_family(&default_family);

        Self {
            db: Arc::new(db),
            default_family,
        }
    }

    /// Creates a registry containing only the embedded fallback font.
    pub fn embedded_only() -> Self {
        Self::new(Vec::new())
    }

    /// Returns the default loaded font family name.
    pub fn default_family(&self) -> &str {
        &self.default_family
    }

    /// Builds a `usvg::FontdbResolver` backed by this shared `Arc<fontdb::Database>`.
    pub fn make_resolver(&self) -> FontdbResolver {
        let shared = Arc::clone(&self.db);
        FontdbResolver::new(move || shared)
    }

    /// Resolves a family name from a requested font file stem, falling back to `default_family`.
    pub fn resolve_family(&self, preferred: Option<&str>) -> &str {
        if let Some(pref) = preferred {
            let lower = pref.to_ascii_lowercase();
            for face in self.db.faces() {
                for (family, _) in &face.families {
                    if family.to_ascii_lowercase().contains(&lower) {
                        return self.default_family.as_str();
                    }
                }
            }
        }
        &self.default_family
    }
}
