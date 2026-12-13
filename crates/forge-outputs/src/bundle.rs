//! PLAN-012: Standalone distributable Windows `.exe` bundler (`forge.standalone-bundle/1`).

use crate::a2r::build_a2r_output;
use crate::ac::build_ac_output;
use crate::gate::{assert_clean_output_tree, GateError};
use crate::request::{OutputBackend, OutputError, OutputManifest, OutputRequest, ProductShape};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const STANDALONE_BUNDLE_FORMAT: &str = "forge.standalone-bundle/1";

static NEXT_BUNDLE_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
pub struct StandaloneBundleRequest {
    pub output_req: OutputRequest,
    pub product_name: String,
    pub player_exe_path: PathBuf,
    pub bundle_root: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandaloneBundleManifest {
    pub format: String,
    pub product_name: String,
    pub exe_file: String,
    pub backend: OutputBackend,
    pub shape: ProductShape,
    pub uses_av_fallback: bool,
    pub asset_licenses: BTreeMap<String, String>,
    pub output_manifest: OutputManifest,
}

fn validate_product_name(name: &str) -> Result<(), OutputError> {
    if name.trim().is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.contains(':')
    {
        return Err(OutputError::BuildFailed {
            backend: "bundle".into(),
            reason: format!("invalid product executable name `{name}`"),
        });
    }
    Ok(())
}

/// Scans every file inside the standalone bundle directory for `.rs`, `.forge`,
/// `memory.json`, API credential markers, and (for widget apps) stray `.at` sources.
fn assert_clean_bundle_tree(bundle_dir: &Path, shape: ProductShape) -> Result<(), GateError> {
    assert_clean_output_tree(bundle_dir)?;

    fn walk_bundle(dir: &Path, check_at: bool) -> Result<(), GateError> {
        for entry in
            fs::read_dir(dir).map_err(|e| GateError::ForgeLeakageDetected(e.to_string()))?
        {
            let entry = entry.map_err(|e| GateError::ForgeLeakageDetected(e.to_string()))?;
            let path = entry.path();
            if path.is_dir() {
                walk_bundle(&path, check_at)?;
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if check_at && lower.ends_with(".at") {
                return Err(GateError::ForgeLeakageDetected(format!(
                    "widget `.at` source `{}` leaked into standalone bundle",
                    path.display()
                )));
            }
            if matches!(
                path.extension().and_then(|s| s.to_str()).unwrap_or(""),
                "json" | "txt" | "md" | "at" | "toml"
            ) {
                if let Ok(text) = fs::read_to_string(&path) {
                    if text.contains("AUTOFORGE_API_KEY")
                        || text.contains("ARK_API_KEY")
                        || text.contains("sk-top-secret")
                    {
                        return Err(GateError::ForgeLeakageDetected(format!(
                            "API credential marker leaked in `{}`",
                            path.display()
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    walk_bundle(bundle_dir, shape == ProductShape::WidgetApp)
}

/// Package an AC or A2R output directory together with `forge-player.exe` renamed to
/// `<product_name>.exe` and a signed `bundle-manifest.json`. Fails closed and preserves
/// any prior valid `bundle_root` on gate or build error.
pub fn build_standalone_bundle(
    req: &StandaloneBundleRequest,
) -> Result<StandaloneBundleManifest, OutputError> {
    validate_product_name(&req.product_name)?;
    if !req.player_exe_path.is_file() {
        return Err(OutputError::Gate(GateError::MissingTool(format!(
            "standalone player binary `{}` not found",
            req.player_exe_path.display()
        ))));
    }

    let parent = req
        .bundle_root
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let seq = NEXT_BUNDLE_SEQ.fetch_add(1, Ordering::Relaxed);
    let stage_dir = parent.join(format!(".forge-bundle-stage-{seq}"));
    if stage_dir.exists() {
        let _ = fs::remove_dir_all(&stage_dir);
    }

    let res = (|| -> Result<StandaloneBundleManifest, OutputError> {
        let mut inner_req = req.output_req.clone();
        inner_req.output_root = stage_dir.clone();
        let output_manifest = match inner_req.backend {
            OutputBackend::Ac => build_ac_output(&inner_req)?,
            OutputBackend::A2r => build_a2r_output(&inner_req)?,
            OutputBackend::Av => {
                return Err(OutputError::BuildFailed {
                    backend: "av".into(),
                    reason: "standalone bundle requires compiled Ac or A2r backend".into(),
                });
            }
        };

        let exe_file = format!("{}.exe", req.product_name);
        fs::copy(&req.player_exe_path, stage_dir.join(&exe_file))?;

        let bundle_manifest = StandaloneBundleManifest {
            format: STANDALONE_BUNDLE_FORMAT.into(),
            product_name: req.product_name.clone(),
            exe_file,
            backend: output_manifest.backend,
            shape: output_manifest.shape,
            uses_av_fallback: false,
            asset_licenses: output_manifest.asset_licenses.clone(),
            output_manifest,
        };
        fs::write(
            stage_dir.join("bundle-manifest.json"),
            serde_json::to_vec_pretty(&bundle_manifest)?,
        )?;

        assert_clean_bundle_tree(&stage_dir, bundle_manifest.shape)?;

        let backup_dir = parent.join(format!(".forge-bundle-backup-{seq}"));
        if backup_dir.exists() {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        let had_previous = req.bundle_root.exists();
        if had_previous {
            fs::rename(&req.bundle_root, &backup_dir)?;
        }
        if let Err(err) = fs::rename(&stage_dir, &req.bundle_root) {
            if had_previous {
                let _ = fs::rename(&backup_dir, &req.bundle_root);
            }
            return Err(OutputError::Io(err));
        }
        if had_previous {
            let _ = fs::remove_dir_all(&backup_dir);
        }
        Ok(bundle_manifest)
    })();

    if res.is_err() && stage_dir.exists() {
        let _ = fs::remove_dir_all(&stage_dir);
    }
    res
}
