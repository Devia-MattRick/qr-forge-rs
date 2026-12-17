//! ISO/IEC 18004 QR matrix encoding and semantic module classification (`AnnotatedMatrix`).

use qrcodegen::{Mask, QrCode, QrSegment, Version};

use crate::error::CoreError;
use crate::spec::EccLevel;

/// Semantic role of every coordinate `(x, y)` in an ISO/IEC 18004 QR matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModuleRole {
    /// Part of one of the three 7×7 finder patterns.
    Finder,
    /// 1-module white separator surrounding each finder pattern.
    Separator,
    /// 5×5 alignment pattern (versions 2..=40).
    Alignment,
    /// Alternating dark/light timing lines on row 6 and column 6.
    Timing,
    /// Format information modules (plus the dark module at `(8, size - 8)`).
    FormatInfo,
    /// Version information blocks (versions 7..=40).
    VersionInfo,
    /// Dark data or error-correction codeword module.
    Data,
    /// Light (background) data/ECC module.
    Empty,
}

impl ModuleRole {
    /// Returns `true` if this module is part of an ISO/IEC 18004 functional/structural pattern
    /// that must NEVER be occluded by a center logo knockout.
    pub const fn is_structural(self) -> bool {
        matches!(
            self,
            Self::Finder
                | Self::Separator
                | Self::Alignment
                | Self::Timing
                | Self::FormatInfo
                | Self::VersionInfo
        )
    }
}

/// Encoded QR matrix paired with per-coordinate semantic role classification.
#[derive(Debug, Clone)]
pub struct AnnotatedMatrix {
    version: u8,
    size: usize,
    ecc: EccLevel,
    dark: Vec<bool>,
    roles: Vec<ModuleRole>,
}

impl AnnotatedMatrix {
    /// Encodes `payload` with at least `min_version` (in `1..=40`) and `ecc`.
    pub fn encode(payload: &str, ecc: EccLevel, min_version: u8) -> Result<Self, CoreError> {
        let clamped_min = min_version.clamp(1, 40);
        let segs = QrSegment::make_segments(payload);
        let qr = QrCode::encode_segments_advanced(
            &segs,
            ecc.to_qrcodegen(),
            Version::new(clamped_min),
            Version::MAX,
            None::<Mask>,
            true,
        )
        .map_err(|e| CoreError::EncodeFailed {
            reason: format!("qrcodegen capacity error: {e:?}"),
        })?;

        let version = qr.version().value();
        let size_i32 = qr.size();
        let size = usize::try_from(size_i32).map_err(|err| CoreError::EncodeFailed {
            reason: format!("negative matrix size: {err}"),
        })?;

        let total = size.saturating_mul(size);
        let mut dark = vec![false; total];
        let mut roles = vec![ModuleRole::Empty; total];

        // 1. Copy dark/light values
        for y in 0..size {
            for x in 0..size {
                let is_dark =
                    qr.get_module(i32::try_from(x).unwrap_or(0), i32::try_from(y).unwrap_or(0));
                let idx = y * size + x;
                if let Some(cell) = dark.get_mut(idx) {
                    *cell = is_dark;
                }
                if let Some(role) = roles.get_mut(idx) {
                    *role = if is_dark {
                        ModuleRole::Data
                    } else {
                        ModuleRole::Empty
                    };
                }
            }
        }

        // 2. Classify structural functional patterns in ISO/IEC 18004 order
        mark_timing(&mut roles, size);
        mark_alignments(&mut roles, version, size);
        mark_version_info(&mut roles, version, size);
        mark_format_info(&mut roles, size);
        mark_separators(&mut roles, size);
        mark_finders(&mut roles, size);

        Ok(Self {
            version,
            size,
            ecc,
            dark,
            roles,
        })
    }

    /// QR version (`1..=40`).
    pub const fn version(&self) -> u8 {
        self.version
    }

    /// Matrix width/height in modules (`21 + 4 * (version - 1)`).
    pub const fn size(&self) -> usize {
        self.size
    }

    /// Effective ECC level.
    pub const fn ecc(&self) -> EccLevel {
        self.ecc
    }

    /// Returns whether module `(x, y)` is dark.
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        if x >= self.size || y >= self.size {
            return false;
        }
        self.dark.get(y * self.size + x).copied().unwrap_or(false)
    }

    /// Returns the semantic `ModuleRole` of coordinate `(x, y)`.
    pub fn role(&self, x: usize, y: usize) -> ModuleRole {
        if x >= self.size || y >= self.size {
            return ModuleRole::Empty;
        }
        self.roles
            .get(y * self.size + x)
            .copied()
            .unwrap_or(ModuleRole::Empty)
    }

    /// Returns the top-left coordinates `(x, y)` of the 3 finder patterns.
    pub fn finder_origins(&self) -> [(usize, usize); 3] {
        let far = self.size.saturating_sub(7);
        [(0, 0), (far, 0), (0, far)]
    }
}

fn set_role(roles: &mut [ModuleRole], size: usize, x: usize, y: usize, role: ModuleRole) {
    if x < size
        && y < size
        && let Some(cell) = roles.get_mut(y * size + x)
    {
        *cell = role;
    }
}

fn mark_finders(roles: &mut [ModuleRole], size: usize) {
    let far = size.saturating_sub(7);
    for (ox, oy) in [(0, 0), (far, 0), (0, far)] {
        for dy in 0..7 {
            for dx in 0..7 {
                set_role(roles, size, ox + dx, oy + dy, ModuleRole::Finder);
            }
        }
    }
}

fn mark_separators(roles: &mut [ModuleRole], size: usize) {
    // Top-left separator (col 7, rows 0..=7; row 7, cols 0..=7)
    for i in 0..=7 {
        set_role(roles, size, 7, i, ModuleRole::Separator);
        set_role(roles, size, i, 7, ModuleRole::Separator);
    }
    // Top-right separator
    let right_sep = size.saturating_sub(8);
    for i in 0..=7 {
        set_role(roles, size, right_sep, i, ModuleRole::Separator);
        set_role(roles, size, right_sep + i, 7, ModuleRole::Separator);
    }
    // Bottom-left separator
    let bottom_sep = size.saturating_sub(8);
    for i in 0..=7 {
        set_role(roles, size, i, bottom_sep, ModuleRole::Separator);
        set_role(roles, size, 7, bottom_sep + i, ModuleRole::Separator);
    }
}

fn mark_timing(roles: &mut [ModuleRole], size: usize) {
    for i in 8..size.saturating_sub(8) {
        set_role(roles, size, i, 6, ModuleRole::Timing);
        set_role(roles, size, 6, i, ModuleRole::Timing);
    }
}

fn mark_format_info(roles: &mut [ModuleRole], size: usize) {
    // Around top-left finder (row 8 and col 8)
    for i in 0..=8 {
        if i != 6 {
            set_role(roles, size, i, 8, ModuleRole::FormatInfo);
            set_role(roles, size, 8, i, ModuleRole::FormatInfo);
        }
    }
    // Top-right format info (row 8, last 8 cols)
    for x in size.saturating_sub(8)..size {
        set_role(roles, size, x, 8, ModuleRole::FormatInfo);
    }
    // Bottom-left format info + dark module (col 8, last 8 rows)
    for y in size.saturating_sub(8)..size {
        set_role(roles, size, 8, y, ModuleRole::FormatInfo);
    }
}

fn mark_version_info(roles: &mut [ModuleRole], version: u8, size: usize) {
    if version < 7 {
        return;
    }
    let start = size.saturating_sub(11);
    for i in 0..6 {
        for j in 0..3 {
            // Top-right 3×6 block
            set_role(roles, size, start + j, i, ModuleRole::VersionInfo);
            // Bottom-left 6×3 block
            set_role(roles, size, i, start + j, ModuleRole::VersionInfo);
        }
    }
}

fn mark_alignments(roles: &mut [ModuleRole], version: u8, size: usize) {
    let centers = alignment_centers(version, size);
    let last = centers.len().saturating_sub(1);
    for (iy, &cy) in centers.iter().enumerate() {
        for (ix, &cx) in centers.iter().enumerate() {
            // Skip the three corners occupied by finder patterns
            if ((ix == 0 || ix == last) && iy == 0) || (ix == 0 && iy == last) {
                continue;
            }
            for dy in 0..5usize {
                for dx in 0..5usize {
                    let x = cx + dx - 2;
                    let y = cy + dy - 2;
                    set_role(roles, size, x, y, ModuleRole::Alignment);
                }
            }
        }
    }
}

/// Computes ISO/IEC 18004 alignment pattern center coordinates (identical to Nayuki's algorithm).
fn alignment_centers(version: u8, size: usize) -> Vec<usize> {
    if version <= 1 {
        return Vec::new();
    }
    let num_align = usize::from(version) / 7 + 2;
    let step = if version == 32 {
        26
    } else {
        (usize::from(version) * 4 + num_align * 2 + 1) / (num_align * 2 - 2) * 2
    };
    let mut coords = Vec::with_capacity(num_align);
    coords.push(6);
    let mut pos = size - 7;
    let mut tail = Vec::with_capacity(num_align.saturating_sub(1));
    for _ in 0..(num_align - 1) {
        tail.push(pos);
        pos = pos.saturating_sub(step);
    }
    tail.reverse();
    coords.extend(tail);
    coords
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_role(m: &AnnotatedMatrix, target: ModuleRole) -> usize {
        let mut n = 0;
        for y in 0..m.size() {
            for x in 0..m.size() {
                if m.role(x, y) == target {
                    n += 1;
                }
            }
        }
        n
    }

    #[test]
    fn classifies_versions_1_2_7_40_accurately() {
        // Version 1: 21x21, 147 Finder, 0 Alignment, 0 VersionInfo
        let v1 = AnnotatedMatrix::encode("https://a.co", EccLevel::L, 1).unwrap();
        assert_eq!(v1.version(), 1);
        assert_eq!(v1.size(), 21);
        assert_eq!(count_role(&v1, ModuleRole::Finder), 147);
        assert_eq!(count_role(&v1, ModuleRole::Alignment), 0);
        assert_eq!(count_role(&v1, ModuleRole::VersionInfo), 0);

        // Version 2: 25x25, 1 Alignment pattern (25 modules)
        let v2 = AnnotatedMatrix::encode("https://a.co", EccLevel::L, 2).unwrap();
        assert_eq!(v2.version(), 2);
        assert_eq!(count_role(&v2, ModuleRole::Finder), 147);
        assert_eq!(count_role(&v2, ModuleRole::Alignment), 25);
        assert_eq!(count_role(&v2, ModuleRole::VersionInfo), 0);

        // Version 7: 45x45, 6 Alignment patterns (150 modules, 2 overlap timing) + 36 VersionInfo
        let v7 = AnnotatedMatrix::encode("https://a.co", EccLevel::L, 7).unwrap();
        assert_eq!(v7.version(), 7);
        assert_eq!(count_role(&v7, ModuleRole::Finder), 147);
        assert_eq!(count_role(&v7, ModuleRole::VersionInfo), 36);
        assert!(count_role(&v7, ModuleRole::Alignment) >= 140);

        // Version 40: 177x177, 147 Finder, 36 VersionInfo
        let v40 = AnnotatedMatrix::encode("https://a.co", EccLevel::L, 40).unwrap();
        assert_eq!(v40.version(), 40);
        assert_eq!(v40.size(), 177);
        assert_eq!(count_role(&v40, ModuleRole::Finder), 147);
        assert_eq!(count_role(&v40, ModuleRole::VersionInfo), 36);
    }
}
