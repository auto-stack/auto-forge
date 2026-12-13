use crate::gate::{assert_clean_output_tree, validate_pre_export_gate, GateError};
use forge_project::{verify_source_package, SourcePackageError, SourcePackageManifest};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

static NEXT_STAGE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputBackend {
    Av,
    Ac,
    A2r,
}

impl OutputBackend {
    pub fn as_str(&self) -> &'static str {
        match self {
            OutputBackend::Av => "av",
            OutputBackend::Ac => "ac",
            OutputBackend::A2r => "a2r",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProductShape {
    WidgetApp,
    Topdown2d,
    Scene3d,
}

#[derive(Clone, Debug)]
pub struct OutputRequest {
    pub source_package_dir: PathBuf,
    pub output_root: PathBuf,
    pub backend: OutputBackend,
    pub sdk_identity: String,
    pub grants: Vec<String>,
    pub ac_text_runtime_lib: Option<PathBuf>,
    pub rustc_path: Option<PathBuf>,
    pub simulate_publish_fault: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputManifest {
    pub format: String,
    pub project_id: String,
    pub revision_seq: u64,
    pub backend: OutputBackend,
    pub shape: ProductShape,
    pub abi: String,
    pub uses_av_fallback: bool,
    pub sdk_version: String,
    pub runtime_precondition: String,
    pub source_hashes: BTreeMap<String, String>,
    pub asset_licenses: BTreeMap<String, String>,
    pub entry_module: String,
}

#[derive(Debug, Error)]
pub enum OutputError {
    #[error(transparent)]
    SourcePackage(#[from] SourcePackageError),

    #[error(transparent)]
    Gate(#[from] GateError),

    #[error("build failed for `{backend}`: {reason}")]
    BuildFailed { backend: String, reason: String },

    #[error("cold execution failed for `{backend}`: {reason}")]
    ExecutionFailed { backend: String, reason: String },

    #[error("simulated publish failure before promoting staged output")]
    SimulatedPublishFault,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub(crate) fn load_verified_package_sources(
    req: &OutputRequest,
) -> Result<
    (
        SourcePackageManifest,
        BTreeMap<String, String>,
        ProductShape,
    ),
    OutputError,
> {
    let manifest = verify_source_package(&req.source_package_dir)?;
    let mut sources = BTreeMap::new();
    for rel in manifest.files.keys() {
        let content = fs::read_to_string(req.source_package_dir.join(rel))?;
        sources.insert(rel.clone(), content);
    }
    validate_pre_export_gate(
        &req.source_package_dir,
        &manifest,
        &sources,
        &req.sdk_identity,
        &req.grants,
    )?;

    let shape = if sources.values().any(|s| s.contains("view-3d")) {
        ProductShape::Scene3d
    } else if sources.values().any(|s| s.contains("view-2d")) {
        ProductShape::Topdown2d
    } else {
        ProductShape::WidgetApp
    };
    Ok((manifest, sources, shape))
}

pub(crate) fn atomic_stage_and_publish<F>(
    output_root: &Path,
    simulate_fault: bool,
    build_fn: F,
) -> Result<OutputManifest, OutputError>
where
    F: FnOnce(&Path) -> Result<OutputManifest, OutputError>,
{
    let parent = output_root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let seq = NEXT_STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let stage_dir = parent.join(format!(".forge-output-stage-{seq}"));
    if stage_dir.exists() {
        let _ = fs::remove_dir_all(&stage_dir);
    }
    fs::create_dir_all(&stage_dir)?;

    let res = (|| -> Result<OutputManifest, OutputError> {
        let manifest = build_fn(&stage_dir)?;
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
        fs::write(stage_dir.join("output-manifest.json"), manifest_bytes)?;
        assert_clean_output_tree(&stage_dir)?;

        if simulate_fault {
            return Err(OutputError::SimulatedPublishFault);
        }

        // Preserve any previous last-good directory safely until staged directory swaps cleanly.
        let backup_dir = parent.join(format!(".forge-output-backup-{seq}"));
        if backup_dir.exists() {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        let had_previous = output_root.exists();
        if had_previous {
            fs::rename(output_root, &backup_dir)?;
        }
        if let Err(err) = fs::rename(&stage_dir, output_root) {
            if had_previous {
                let _ = fs::rename(&backup_dir, output_root);
            }
            return Err(OutputError::Io(err));
        }
        if had_previous {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        Ok(manifest)
    })();

    if res.is_err() {
        let _ = fs::remove_dir_all(&stage_dir);
    }
    res
}
