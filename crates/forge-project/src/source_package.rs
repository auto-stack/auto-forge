use crate::auth::{check_path_within_root, is_reparse_or_symlink};
use crate::model::{sha256_hex, ProjectError, DEFAULT_SCHEMA_ID};
use crate::store::ForgeProject;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const SOURCE_PACKAGE_FORMAT: &str = "forge.source-package/1";
pub const SUPPORTED_SDK_VERSION: &str = "ace-av-sdk/2026.12";
pub const MANIFEST_FILENAME: &str = "forge-source-package.json";
const ALLOWED_ASSET_LICENSES: &[&str] = &[
    // Legacy and generated assets may have no recorded license. Do not
    // reinterpret the absence of metadata as a grant such as CC0.
    "NOASSERTION",
    "MIT",
    "Apache-2.0",
    "CC0-1.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
];
const ALLOWED_CAPABILITIES: &[&str] =
    &["graphics", "input", "age.packages.v1", "ac.runtime.text.v1"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetPackageEntry {
    pub sha256: String,
    pub license: String,
    pub source_origin: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourcePackageManifest {
    pub format: String,
    pub project_id: String,
    /// Legacy packages can build to a fresh destination but cannot claim an existing one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher_id: Option<String>,
    pub revision_seq: u64,
    pub schema_id: String,
    pub sdk_version: String,
    pub required_capabilities: Vec<String>,
    /// Honest distribution boundary: a source package requires the ACE/AV toolchain/SDK
    /// and is explicitly NOT a standalone native executable.
    pub runtime_precondition: String,
    pub standalone_executable: bool,
    pub files: BTreeMap<String, String>,
    pub assets: BTreeMap<String, AssetPackageEntry>,
}

#[derive(Debug, Error)]
pub enum SourcePackageError {
    #[error("unsupported source package format `{0}`")]
    UnsupportedFormat(String),

    #[error("unsupported SDK version `{0}` (expected `{SUPPORTED_SDK_VERSION}`)")]
    UnsupportedSdk(String),

    #[error("unknown or unauthorized capability requested by source package: `{0}`")]
    UnknownCapability(String),

    #[error("source package missing declared source file `{0}`")]
    MissingFile(String),

    #[error("source package missing declared asset `{0}`")]
    MissingAsset(String),

    #[error("integrity hash mismatch for `{rel_path}`: expected {expected}, got {actual}")]
    HashMismatch {
        rel_path: String,
        expected: String,
        actual: String,
    },

    #[error("asset `{rel_path}` lacks an allowlisted license (`{license}`)")]
    MissingAssetLicense { rel_path: String, license: String },

    #[error("source package contains reparse point or symlink escape at `{}`", .0.display())]
    UnsafePath(PathBuf),

    #[error("source package manifest missing or invalid: {0}")]
    InvalidManifest(String),

    #[error(transparent)]
    Project(#[from] ProjectError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Exports only ordinary `.at` source files and licensed assets into a cold `forge.source-package/1`
/// directory (never exports `.forge/` metadata or API secrets).
pub fn export_source_package(
    project: &ForgeProject,
    asset_licenses: &BTreeMap<String, (String, String)>,
    required_capabilities: &[String],
    dest_dir: &Path,
) -> Result<SourcePackageManifest, SourcePackageError> {
    if dest_dir.exists() && is_reparse_or_symlink(dest_dir)? {
        return Err(SourcePackageError::UnsafePath(dest_dir.to_path_buf()));
    }
    fs::create_dir_all(dest_dir)?;

    let mut file_hashes = BTreeMap::new();
    for (rel_path, content) in &project.source_files {
        check_path_within_root(dest_dir, rel_path)?;
        let out_path = dest_dir.join(rel_path);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let bytes = content.as_bytes();
        fs::write(&out_path, bytes)?;
        file_hashes.insert(rel_path.clone(), sha256_hex(bytes));
    }

    let mut asset_entries = BTreeMap::new();
    for (rel_path, bytes) in &project.asset_files {
        check_path_within_root(dest_dir, rel_path)?;
        let (license, origin) = asset_licenses.get(rel_path).cloned().ok_or_else(|| {
            SourcePackageError::MissingAssetLicense {
                rel_path: rel_path.clone(),
                license: String::new(),
            }
        })?;
        if !ALLOWED_ASSET_LICENSES.contains(&license.trim()) {
            return Err(SourcePackageError::MissingAssetLicense {
                rel_path: rel_path.clone(),
                license,
            });
        }
        let out_path = dest_dir.join(rel_path);
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&out_path, bytes)?;
        asset_entries.insert(
            rel_path.clone(),
            AssetPackageEntry {
                sha256: sha256_hex(bytes),
                license,
                source_origin: origin,
            },
        );
    }

    for cap in required_capabilities {
        if !ALLOWED_CAPABILITIES.contains(&cap.as_str()) {
            return Err(SourcePackageError::UnknownCapability(cap.clone()));
        }
    }

    let manifest = SourcePackageManifest {
        format: SOURCE_PACKAGE_FORMAT.into(),
        project_id: project.revision.project_id.clone(),
        publisher_id: Some(crate::journal::publisher_id(&project.roots.root)?),
        revision_seq: project.revision.seq,
        schema_id: if project.revision.schema_id.is_empty() {
            DEFAULT_SCHEMA_ID.into()
        } else {
            project.revision.schema_id.clone()
        },
        sdk_version: SUPPORTED_SDK_VERSION.into(),
        required_capabilities: if required_capabilities.is_empty() {
            vec!["graphics".into(), "input".into()]
        } else {
            required_capabilities.to_vec()
        },
        runtime_precondition:
            "Requires ACE/AV SDK toolchain to execute ordinary .at sources; NOT a standalone native exe."
                .into(),
        standalone_executable: false,
        files: file_hashes,
        assets: asset_entries,
    };

    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    fs::write(dest_dir.join(MANIFEST_FILENAME), manifest_bytes)?;
    Ok(manifest)
}

/// Strictly verifies a `forge.source-package/1` directory without modifying any external target.
pub fn verify_source_package(pkg_dir: &Path) -> Result<SourcePackageManifest, SourcePackageError> {
    if !pkg_dir.is_dir() || is_reparse_or_symlink(pkg_dir)? {
        return Err(SourcePackageError::UnsafePath(pkg_dir.to_path_buf()));
    }
    let manifest_path = pkg_dir.join(MANIFEST_FILENAME);
    if !manifest_path.exists() {
        return Err(SourcePackageError::InvalidManifest(
            "missing forge-source-package.json".into(),
        ));
    }
    let raw = fs::read_to_string(&manifest_path)?;
    let manifest: SourcePackageManifest = serde_json::from_str(&raw)?;

    if manifest.format != SOURCE_PACKAGE_FORMAT {
        return Err(SourcePackageError::UnsupportedFormat(manifest.format));
    }
    if manifest
        .publisher_id
        .as_ref()
        .is_some_and(|id| id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(SourcePackageError::InvalidManifest(
            "invalid publisher ID".into(),
        ));
    }
    if manifest.sdk_version != SUPPORTED_SDK_VERSION {
        return Err(SourcePackageError::UnsupportedSdk(manifest.sdk_version));
    }
    if manifest.standalone_executable {
        return Err(SourcePackageError::InvalidManifest(
            "source package must not claim standalone_executable = true".into(),
        ));
    }
    for cap in &manifest.required_capabilities {
        if !ALLOWED_CAPABILITIES.contains(&cap.as_str()) {
            return Err(SourcePackageError::UnknownCapability(cap.clone()));
        }
    }
    if manifest.files.is_empty() {
        return Err(SourcePackageError::InvalidManifest(
            "source closure contains zero .at files".into(),
        ));
    }

    let mut seen_rel = BTreeSet::new();
    for (rel_path, expected_sha) in &manifest.files {
        if rel_path.starts_with(".forge/") || rel_path.contains("/.forge/") {
            return Err(SourcePackageError::InvalidManifest(format!(
                "source package must not include internal metadata `{rel_path}`"
            )));
        }
        check_path_within_root(pkg_dir, rel_path)?;
        let full = pkg_dir.join(rel_path);
        if !full.is_file() || is_reparse_or_symlink(&full)? {
            return Err(SourcePackageError::MissingFile(rel_path.clone()));
        }
        let actual = sha256_hex(&fs::read(&full)?);
        if &actual != expected_sha {
            return Err(SourcePackageError::HashMismatch {
                rel_path: rel_path.clone(),
                expected: expected_sha.clone(),
                actual,
            });
        }
        seen_rel.insert(rel_path.clone());
    }

    for (rel_path, entry) in &manifest.assets {
        if !ALLOWED_ASSET_LICENSES.contains(&entry.license.trim()) {
            return Err(SourcePackageError::MissingAssetLicense {
                rel_path: rel_path.clone(),
                license: entry.license.clone(),
            });
        }
        check_path_within_root(pkg_dir, rel_path)?;
        let full = pkg_dir.join(rel_path);
        if !full.is_file() || is_reparse_or_symlink(&full)? {
            return Err(SourcePackageError::MissingAsset(rel_path.clone()));
        }
        let actual = sha256_hex(&fs::read(&full)?);
        if actual != entry.sha256 {
            return Err(SourcePackageError::HashMismatch {
                rel_path: rel_path.clone(),
                expected: entry.sha256.clone(),
                actual,
            });
        }
    }

    Ok(manifest)
}

/// Verifies `pkg_dir` strictly BEFORE mutating `dest_root`. On any verification error,
/// `dest_root` is completely untouched.
pub fn import_source_package(
    pkg_dir: &Path,
    dest_root: &Path,
) -> Result<(SourcePackageManifest, ForgeProject), SourcePackageError> {
    let manifest = verify_source_package(pkg_dir)?;

    if dest_root.exists() && is_reparse_or_symlink(dest_root)? {
        return Err(SourcePackageError::UnsafePath(dest_root.to_path_buf()));
    }
    fs::create_dir_all(dest_root)?;

    for rel_path in manifest.files.keys() {
        check_path_within_root(dest_root, rel_path)?;
        let src = pkg_dir.join(rel_path);
        let dst = dest_root.join(rel_path);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst)?;
    }

    for rel_path in manifest.assets.keys() {
        check_path_within_root(dest_root, rel_path)?;
        let src = pkg_dir.join(rel_path);
        let dst = dest_root.join(rel_path);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(src, dst)?;
    }

    let licenses = manifest
        .assets
        .iter()
        .map(|(path, entry)| (path.clone(), entry.license.clone()))
        .collect();
    let opened = ForgeProject::open_with_asset_licenses(dest_root, &licenses)?;
    Ok((manifest, opened))
}
