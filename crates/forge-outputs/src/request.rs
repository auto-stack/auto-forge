use crate::gate::{assert_clean_output_tree, validate_pre_export_gate, GateError};
use forge_project::{verify_source_package, SourcePackageError, SourcePackageManifest};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher_id: Option<String>,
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
    #[error("unsafe or modified export directory `{}`, select a new or empty folder", .0.display())]
    UnsafeTarget(PathBuf),

    #[error("export cancelled before publication")]
    Cancelled,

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
    req: &OutputRequest,
    build_fn: F,
) -> Result<OutputManifest, OutputError>
where
    F: FnOnce(&Path) -> Result<OutputManifest, OutputError>,
{
    let output_root = &req.output_root;
    crate::validate_output_path(output_root, &req.source_package_dir)?;
    let parent = crate::publish::parent(output_root);
    fs::create_dir_all(parent)?;
    let scratch = tempfile::Builder::new()
        .prefix(".forge-publish-")
        .tempdir_in(parent)?;
    let stage = scratch.path().join("native");
    fs::create_dir(&stage)?;
    let manifest = build_fn(&stage)?;
    fs::write(
        stage.join("output-manifest.json"),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    assert_clean_output_tree(&stage)?;
    if req.simulate_publish_fault {
        return Err(OutputError::SimulatedPublishFault);
    }
    crate::publish::publish(&stage, output_root, &manifest, None, || false)?;
    Ok(manifest)
}
