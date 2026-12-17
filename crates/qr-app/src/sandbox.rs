//! Capability-based filesystem sandbox (`cap-std`) and 2PC atomic staging (`tempfile`).
//!
//! All file reads happen through `cap_std::fs::Dir` handles (preventing symlink/TOCTOU escapes),
//! and all QR writes require a sealed `qr_verify::VerifiedArtifacts` proof.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::path::{Component, Path, PathBuf};

use cap_std::ambient_authority;
use cap_std::fs::Dir;
use qr_core::spec::{BrandId, BrandProfile, OutputFormat, SafeBasename};
use qr_render::sanitizer::MAX_LOGO_FILE_BYTES;
use qr_verify::VerifiedArtifacts;
use tempfile::NamedTempFile;

use crate::error::AppError;

/// Maximum allowed TOML profile file size (256 KiB).
const MAX_TOML_BYTES: usize = 256 * 1024;
/// Maximum allowed font file size (16 MiB).
const MAX_FONT_BYTES: usize = 16 * 1024 * 1024;

/// Sandboxed filesystem environment separating brands, assets, and output directories.
pub struct SandboxEnv {
    brands_dir: Dir,
    assets_dir: Dir,
    output_dir: Dir,
    output_root: PathBuf,
}

impl std::fmt::Debug for SandboxEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SandboxEnv").finish_non_exhaustive()
    }
}

impl SandboxEnv {
    /// Opens capability-based directory handles for `brands_path`, `assets_path`, and `output_path`.
    ///
    /// Creates `output_path` if it does not yet exist.
    pub fn open(
        brands_path: &Path,
        assets_path: &Path,
        output_path: &Path,
    ) -> Result<Self, AppError> {
        if !output_path.exists() {
            std::fs::create_dir_all(output_path).map_err(|err| AppError::Internal {
                detail: format!("failed to create output directory: {err}"),
            })?;
        }
        let brands_dir =
            Dir::open_ambient_dir(brands_path, ambient_authority()).map_err(|err| {
                AppError::Internal {
                    detail: format!("failed to open brands directory: {err}"),
                }
            })?;
        let assets_dir =
            Dir::open_ambient_dir(assets_path, ambient_authority()).map_err(|err| {
                AppError::Internal {
                    detail: format!("failed to open assets directory: {err}"),
                }
            })?;
        let output_dir =
            Dir::open_ambient_dir(output_path, ambient_authority()).map_err(|err| {
                AppError::Internal {
                    detail: format!("failed to open output directory: {err}"),
                }
            })?;
        let output_root = std::fs::canonicalize(output_path).map_err(|err| AppError::Internal {
            detail: format!("failed to canonicalize output directory: {err}"),
        })?;

        Ok(Self {
            brands_dir,
            assets_dir,
            output_dir,
            output_root,
        })
    }

    /// Loads and parses `brands/<brand_id>.toml`.
    pub fn load_brand(&self, brand_id: &BrandId) -> Result<BrandProfile, AppError> {
        let filename = format!("{}.toml", brand_id.as_str());
        let bytes = read_bounded_file(&self.brands_dir, &filename, MAX_TOML_BYTES).map_err(
            |err| match err {
                AppError::PathSandbox { .. } => err,
                _ => AppError::BrandNotFound {
                    brand_id: brand_id.as_str().to_owned(),
                },
            },
        )?;
        let text = std::str::from_utf8(&bytes).map_err(|err| AppError::BrandParse {
            brand_id: brand_id.as_str().to_owned(),
            detail: format!("UTF-8 error: {err}"),
        })?;
        toml::from_str::<BrandProfile>(text).map_err(|err| AppError::BrandParse {
            brand_id: brand_id.as_str().to_owned(),
            detail: err.to_string(),
        })
    }

    /// Reads an asset file (e.g. `logos/acme-mark.svg`) safely inside `--assets-dir`.
    pub fn read_asset(&self, rel_path: &str) -> Result<Vec<u8>, AppError> {
        validate_relative_subpath(rel_path)?;
        read_bounded_file(&self.assets_dir, rel_path, MAX_LOGO_FILE_BYTES)
    }

    /// Reads an existing generated file inside `--output-dir` for `qr_verify`.
    pub fn read_output_file(&self, rel_path: &str) -> Result<Vec<u8>, AppError> {
        validate_relative_subpath(rel_path)?;
        read_bounded_file(&self.output_dir, rel_path, MAX_LOGO_FILE_BYTES)
    }

    /// Lists available brand profiles in deterministic sorted order.
    pub fn list_brands(&self) -> Result<Vec<BrandSummary>, AppError> {
        let mut summaries = Vec::new();
        let entries = self
            .brands_dir
            .entries()
            .map_err(|err| AppError::Internal {
                detail: format!("failed to list brands directory: {err}"),
            })?;
        for entry_res in entries {
            let Ok(entry) = entry_res else {
                continue;
            };
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            let Some(stem) = name_str.strip_suffix(".toml") else {
                continue;
            };
            if let Ok(id) = BrandId::parse(stem)
                && let Ok(profile) = self.load_brand(&id)
            {
                summaries.push(BrandSummary {
                    id: profile.meta.id.as_str().to_owned(),
                    description: profile.meta.description,
                    frame_template: profile.frame.template,
                    logo_enabled: profile.logo.enabled,
                });
            }
        }
        summaries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(summaries)
    }

    /// Lists relative asset filenames inside a subdirectory of `--assets-dir` (e.g. `logos` or `fonts`),
    /// walking nested subdirectories up to 3 levels deep without following symlinks.
    pub fn list_assets_in(&self, subdir: &str) -> Vec<String> {
        let Ok(dir) = self.assets_dir.open_dir(subdir) else {
            return Vec::new();
        };
        let mut names = Vec::new();
        collect_assets_recursive(&dir, subdir, 0, &mut names);
        names.sort();
        names
    }

    /// Loads all `.ttf` / `.otf` font files from `--assets-dir/fonts` into memory once at startup.
    pub fn load_extra_fonts(&self) -> Vec<Vec<u8>> {
        let mut fonts = Vec::new();
        for rel in self.list_assets_in("fonts") {
            let ext_ok = Path::new(&rel).extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")
            });
            if ext_ok && let Ok(bytes) = read_bounded_file(&self.assets_dir, &rel, MAX_FONT_BYTES) {
                fonts.push(bytes);
            }
        }
        fonts
    }

    /// Atomically commits [`VerifiedArtifacts`] into `--output-dir` using 2PC staging (`tempfile` + `sync_all` + `persist`).
    ///
    /// - Requires `VerifiedArtifacts` (compile-time verification gate).
    /// - When `overwrite == false`, fails with `ERR_FILE_EXISTS` if any target file already exists.
    /// - Rejects symlinks at destination paths (anti-TOCTOU).
    pub fn commit_to_sandbox(
        &self,
        verified: &VerifiedArtifacts,
        basename: &SafeBasename,
        formats: &[OutputFormat],
        overwrite: bool,
    ) -> Result<BTreeMap<String, String>, AppError> {
        // Phase 1 (Prepare): collect payloads and check collisions / symlinks before writing anything.
        let mut plan: Vec<(&'static str, String, &[u8])> = Vec::with_capacity(formats.len());
        for &fmt in formats {
            let ext = fmt.extension();
            let filename = format!("{}.{ext}", basename.as_str());
            let target_path = self.output_root.join(&filename);

            if let Ok(meta) = std::fs::symlink_metadata(&target_path) {
                if meta.file_type().is_symlink() {
                    return Err(AppError::PathSandbox {
                        requested: filename,
                    });
                }
                if !overwrite {
                    return Err(AppError::FileExists { file: filename });
                }
            }

            let data: &[u8] = match fmt {
                OutputFormat::Svg => verified.interactive_svg().as_bytes(),
                OutputFormat::Png => verified.png_bytes().ok_or_else(|| AppError::Internal {
                    detail: "PNG format requested but PNG bytes missing".to_owned(),
                })?,
                OutputFormat::Webp => verified.webp_bytes().ok_or_else(|| AppError::Internal {
                    detail: "WebP format requested but WebP bytes missing".to_owned(),
                })?,
            };
            plan.push((ext, filename, data));
        }

        // Phase 2 (Stage): write and fsync all temporary files inside output_root (same volume).
        // If any write fails, dropping `staged` automatically removes every temporary file.
        let mut staged: Vec<(&'static str, String, PathBuf, NamedTempFile)> =
            Vec::with_capacity(plan.len());
        for (ext, filename, data) in plan {
            let mut tmp =
                NamedTempFile::new_in(&self.output_root).map_err(|err| AppError::Internal {
                    detail: format!("failed to create staging file: {err}"),
                })?;
            tmp.write_all(data).map_err(|err| AppError::Internal {
                detail: format!("failed to write staging file: {err}"),
            })?;
            tmp.as_file().sync_all().map_err(|err| AppError::Internal {
                detail: format!("failed to fsync staging file: {err}"),
            })?;
            let target_path = self.output_root.join(&filename);
            staged.push((ext, filename, target_path, tmp));
        }

        // Phase 3 (Commit): re-verify no symlink was raced into place, then atomically persist.
        let mut outputs = BTreeMap::new();
        for (ext, filename, target_path, tmp) in staged {
            if let Ok(meta) = std::fs::symlink_metadata(&target_path)
                && meta.file_type().is_symlink()
            {
                return Err(AppError::PathSandbox {
                    requested: filename,
                });
            }
            if overwrite {
                tmp.persist(&target_path)
                    .map_err(|err| AppError::Internal {
                        detail: format!("atomic commit failed for `{filename}`: {}", err.error),
                    })?;
            } else {
                tmp.persist_noclobber(&target_path).map_err(|err| {
                    if err.error.kind() == std::io::ErrorKind::AlreadyExists {
                        AppError::FileExists {
                            file: filename.clone(),
                        }
                    } else {
                        AppError::Internal {
                            detail: format!("atomic commit failed for `{filename}`: {}", err.error),
                        }
                    }
                })?;
            }
            outputs.insert(ext.to_owned(), filename);
        }

        Ok(outputs)
    }
}

/// Summary of an available brand profile for `qr_list_presets`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct BrandSummary {
    /// Brand profile identifier.
    pub id: String,
    /// Profile description.
    pub description: String,
    /// Configured decorative frame template.
    pub frame_template: qr_core::spec::FrameTemplate,
    /// Whether center logo embedding is enabled by default.
    pub logo_enabled: bool,
}

/// Validates a caller-provided relative subpath before passing it to `cap_std::fs::Dir`.
pub fn validate_relative_subpath(raw: &str) -> Result<(), AppError> {
    if raw.is_empty()
        || raw.len() > 256
        || raw.chars().any(char::is_control)
        || raw.starts_with('-')
        || raw.starts_with('/')
        || raw.starts_with('\\')
    {
        return Err(AppError::PathSandbox {
            requested: sanitize_path_for_error(raw),
        });
    }

    let path = Path::new(raw);
    if path.is_absolute() {
        return Err(AppError::PathSandbox {
            requested: sanitize_path_for_error(raw),
        });
    }

    for comp in path.components() {
        match comp {
            Component::Normal(seg) => {
                if seg.to_str().is_none_or(|s| s.starts_with('-')) {
                    return Err(AppError::PathSandbox {
                        requested: sanitize_path_for_error(raw),
                    });
                }
            }
            Component::CurDir
            | Component::ParentDir
            | Component::RootDir
            | Component::Prefix(_) => {
                return Err(AppError::PathSandbox {
                    requested: sanitize_path_for_error(raw),
                });
            }
        }
    }

    Ok(())
}

fn read_bounded_file(dir: &Dir, rel_path: &str, max_bytes: usize) -> Result<Vec<u8>, AppError> {
    // Reject symlinks explicitly before opening.
    let meta = dir.symlink_metadata(rel_path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            AppError::PathSandbox {
                requested: rel_path.to_owned(),
            }
        } else {
            AppError::Internal {
                detail: format!("unable to access `{rel_path}`"),
            }
        }
    })?;

    if meta.is_symlink() || !meta.is_file() {
        return Err(AppError::PathSandbox {
            requested: rel_path.to_owned(),
        });
    }

    if meta.len() > max_bytes as u64 {
        return Err(AppError::Render(
            qr_render::error::RenderError::AssetUnsafe {
                reason: format!(
                    "file `{rel_path}` exceeds maximum allowed size of {max_bytes} bytes"
                ),
            },
        ));
    }

    let mut file = dir
        .open(rel_path)
        .map_err(|_io_err| AppError::PathSandbox {
            requested: rel_path.to_owned(),
        })?;
    let mut buf = Vec::new();
    let limit = (max_bytes + 1) as u64;
    std::io::Read::by_ref(&mut file)
        .take(limit)
        .read_to_end(&mut buf)
        .map_err(|err| AppError::Internal {
            detail: format!("failed reading `{rel_path}`: {err}"),
        })?;

    if buf.len() > max_bytes {
        return Err(AppError::Render(
            qr_render::error::RenderError::AssetUnsafe {
                reason: format!(
                    "file `{rel_path}` exceeds maximum allowed size of {max_bytes} bytes"
                ),
            },
        ));
    }

    Ok(buf)
}

const MAX_ASSET_WALK_DEPTH: usize = 3;

fn collect_assets_recursive(dir: &Dir, prefix: &str, depth: usize, out: &mut Vec<String>) {
    let Ok(entries) = dir.entries() else {
        return;
    };
    for entry_res in entries {
        let Ok(entry) = entry_res else {
            continue;
        };
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let rel = format!("{prefix}/{name}");
        if ft.is_file() {
            out.push(rel);
        } else if ft.is_dir()
            && depth < MAX_ASSET_WALK_DEPTH
            && let Ok(child) = dir.open_dir(name)
        {
            collect_assets_recursive(&child, &rel, depth + 1, out);
        }
    }
}

fn sanitize_path_for_error(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_control()).take(96).collect()
}
