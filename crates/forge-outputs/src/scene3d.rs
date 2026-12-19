use crate::gate::assert_clean_output_tree;
use crate::receipt::{BackendRunRecord, PhaseStatus, THREE_BACKEND_RECEIPT_FORMAT};
use crate::request::{OutputBackend, OutputError, OutputManifest, ProductShape};
use agp::host::surface_runtime::SurfaceRuntime;
use agp::render3d::{Camera3d, Projection};
use agp::renderer::capture::{compare_png, sha256_hex};
use agp::renderer::device::GpuDevice;
use autographics_auto_driver::lighting_env_scene::{LightingEnvSession, PreparedLightingEnv};
use forge_project::verify_source_package;
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub const SCENE3D_DEFAULT_PIXELS: [f32; 2] = [160.0, 120.0];
pub const SCENE3D_DEFAULT_EYE: [f32; 3] = [0.0, 3.2, 8.5];

pub fn scene3d_default_vp(pixels: [f32; 2], eye: [f32; 3]) -> Mat4 {
    Camera3d {
        eye: Vec3::from_array(eye),
        target: Vec3::ZERO,
        up: Vec3::Y,
        projection: Projection::Perspective {
            fov_y_deg: 45.0,
            aspect: pixels[0] / pixels[1],
            near: 0.1,
            far: 200.0,
        },
    }
    .view_proj()
}

pub fn strip_editor_only_view3d_props(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        if line.trim().starts_with("pickable:") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

pub fn scene3d_source_pairs(sources: &BTreeMap<String, String>) -> (Vec<(String, String)>, String) {
    let mut pairs = Vec::new();
    let mut entry = None;
    for (rel, content) in sources {
        if !rel.ends_with(".at") || rel == "pac.at" {
            continue;
        }
        let stem = Path::new(rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("main")
            .to_string();
        if stem == "main" {
            entry = Some("main".to_string());
        } else if entry.is_none() {
            entry = Some(stem.clone());
        }
        pairs.push((stem, strip_editor_only_view3d_props(content)));
    }
    (pairs, entry.unwrap_or_else(|| "main".to_string()))
}

fn collect_output_at_sources(
    root: &Path,
    cur: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), OutputError> {
    for entry in fs::read_dir(cur)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name().to_string_lossy() != "scene3d" {
                collect_output_at_sources(root, &path, out)?;
            }
        } else if path.extension().and_then(|s| s.to_str()) == Some("at") {
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            if rel != "pac.at" {
                out.insert(rel, fs::read_to_string(&path)?);
            }
        }
    }
    Ok(())
}

/// Cold 3D runner loading a compiled `ac.mod/1` or `a2r.mod/1` `Scene3d` output directory
/// after original source packages are absent (`uses_av_fallback == false`).
pub struct Scene3dColdRunner {
    runtime: SurfaceRuntime,
    session: LightingEnvSession,
    pub manifest: OutputManifest,
}

impl Scene3dColdRunner {
    pub fn open_ac(output_root: &Path) -> Result<Self, OutputError> {
        Self::open_inner(output_root, OutputBackend::Ac)
    }

    pub fn open_a2r(output_root: &Path) -> Result<Self, OutputError> {
        Self::open_inner(output_root, OutputBackend::A2r)
    }

    fn open_inner(output_root: &Path, expected: OutputBackend) -> Result<Self, OutputError> {
        assert_clean_output_tree(output_root)?;
        let manifest: OutputManifest = serde_json::from_str(&fs::read_to_string(
            output_root.join("output-manifest.json"),
        )?)?;
        if manifest.backend != expected
            || manifest.shape != ProductShape::Scene3d
            || manifest.uses_av_fallback
        {
            return Err(OutputError::ExecutionFailed {
                backend: expected.as_str().into(),
                reason: "output manifest is not a valid native Scene3d product".into(),
            });
        }

        let scene = crate::scene3d_runtime::Scene::load(output_root, &manifest.entry_module)
            .map_err(|reason| OutputError::ExecutionFailed {
                backend: expected.as_str().into(),
                reason,
            })?;
        let (pairs, entry) = if let Some(scene) = scene {
            (scene.modules(), scene.entry)
        } else {
            let mut sources = BTreeMap::new();
            collect_output_at_sources(output_root, output_root, &mut sources)?;
            scene3d_source_pairs(&sources)
        };
        if pairs.is_empty() {
            return Err(OutputError::ExecutionFailed {
                backend: expected.as_str().into(),
                reason: "cold Scene3d output directory is missing module descriptors".into(),
            });
        }

        let gpu = GpuDevice::new().map_err(|e| OutputError::ExecutionFailed {
            backend: expected.as_str().into(),
            reason: format!("GPU init failed: {e}"),
        })?;
        let mut runtime = SurfaceRuntime::new(gpu).map_err(|e| OutputError::ExecutionFailed {
            backend: expected.as_str().into(),
            reason: format!("SurfaceRuntime init failed: {e}"),
        })?;

        let eye = Vec3::from_array(SCENE3D_DEFAULT_EYE);
        let vp = scene3d_default_vp(SCENE3D_DEFAULT_PIXELS, SCENE3D_DEFAULT_EYE);
        let mod_dir = output_root.join("scene3d");
        let prepared = match expected {
            OutputBackend::Ac => PreparedLightingEnv::load_ac(
                &pairs,
                &entry,
                &mod_dir,
                SCENE3D_DEFAULT_PIXELS,
                eye,
                vp,
            ),
            OutputBackend::A2r => PreparedLightingEnv::load_a2r(
                &pairs,
                &entry,
                &mod_dir,
                SCENE3D_DEFAULT_PIXELS,
                eye,
                vp,
            ),
            OutputBackend::Av => {
                return Err(OutputError::ExecutionFailed {
                    backend: "av".into(),
                    reason: "AV is not a compiled cold output backend".into(),
                });
            }
        }
        .map_err(|e| OutputError::ExecutionFailed {
            backend: expected.as_str().into(),
            reason: e,
        })?;

        let session = prepared
            .mount(&mut runtime, SCENE3D_DEFAULT_PIXELS, eye, vp)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: expected.as_str().into(),
                reason: e,
            })?;
        if session.backend() != expected.as_str() {
            return Err(OutputError::ExecutionFailed {
                backend: expected.as_str().into(),
                reason: format!(
                    "expected cold backend `{}`, got `{}`",
                    expected.as_str(),
                    session.backend()
                ),
            });
        }

        Ok(Self {
            runtime,
            session,
            manifest,
        })
    }

    pub fn backend(&self) -> &'static str {
        self.session.backend()
    }

    pub fn module_sha256(&self) -> Option<&str> {
        self.session.module_sha256()
    }

    pub fn capture_png(&mut self, label: &str) -> Result<Vec<u8>, OutputError> {
        self.runtime.frame(None, &Default::default()).map_err(|e| {
            OutputError::ExecutionFailed {
                backend: self.backend().into(),
                reason: e.to_string(),
            }
        })?;
        let (_digest, png, _w, _h) = self
            .runtime
            .capture(self.session.surface(), label)
            .ok_or_else(|| OutputError::ExecutionFailed {
                backend: self.backend().into(),
                reason: format!("missing captured frame for `{label}`"),
            })?;
        Ok(png)
    }

    pub fn send(&mut self, message: &str) -> Result<(), OutputError> {
        self.session
            .send(&mut self.runtime, message)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: self.backend().into(),
                reason: e,
            })
    }

    pub fn advance(&mut self, seconds: f32) -> Result<(), OutputError> {
        self.session
            .advance(&mut self.runtime, seconds)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: self.backend().into(),
                reason: e,
            })
    }

    pub fn close(mut self) -> Result<(), OutputError> {
        self.session
            .close(&mut self.runtime)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: self.backend().into(),
                reason: e,
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene3dParityReport {
    pub format: String,
    pub platform: String,
    pub initial_av_vs_ac_max_diff: u8,
    pub initial_av_vs_a2r_max_diff: u8,
    pub post_event_av_vs_ac_max_diff: u8,
    pub post_event_av_vs_a2r_max_diff: u8,
    pub initial_vs_post_event_diff: u8,
    pub av_initial_sha256: String,
    pub ac_initial_sha256: String,
    pub a2r_initial_sha256: String,
    pub av_status: PhaseStatus,
    pub ac_status: PhaseStatus,
    pub a2r_status: PhaseStatus,
    pub records: Vec<BackendRunRecord>,
}

fn check_non_blank_png(label: &str, png: &[u8]) -> Result<(), OutputError> {
    if png.len() < 32 {
        return Err(OutputError::ExecutionFailed {
            backend: "gpu".into(),
            reason: format!("{label}: PNG too small"),
        });
    }
    let img = image::load_from_memory(png)
        .map_err(|e| OutputError::ExecutionFailed {
            backend: "gpu".into(),
            reason: format!("{label}: PNG decode failed: {e}"),
        })?
        .to_rgba8();
    let raw = img.as_raw();
    if raw.len() < 8 {
        return Err(OutputError::ExecutionFailed {
            backend: "gpu".into(),
            reason: format!("{label}: empty pixel buffer"),
        });
    }
    let first = &raw[..4];
    let has_variance = raw
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px.as_slice() != first);
    if !has_variance {
        return Err(OutputError::ExecutionFailed {
            backend: "gpu".into(),
            reason: format!("{label}: rendered uniform/blank solid frame"),
        });
    }
    Ok(())
}

/// Render the same `view-3d` source package on AV, cold AC, and cold A2R,
/// comparing GPU PNG outputs before and after message + time step.
pub fn verify_scene3d_three_backend_parity(
    source_package_dir: &Path,
    ac_output_dir: &Path,
    a2r_output_dir: &Path,
    messages: &[&str],
    advance_secs: f32,
    max_channel_diff: u8,
) -> Result<Scene3dParityReport, OutputError> {
    let pkg = verify_source_package(source_package_dir)?;
    let mut sources = BTreeMap::new();
    for rel in pkg.files.keys() {
        sources.insert(
            rel.clone(),
            fs::read_to_string(source_package_dir.join(rel))?,
        );
    }
    let (pairs, entry) = scene3d_source_pairs(&sources);
    let eye = Vec3::from_array(SCENE3D_DEFAULT_EYE);
    let vp = scene3d_default_vp(SCENE3D_DEFAULT_PIXELS, SCENE3D_DEFAULT_EYE);

    let gpu = GpuDevice::new().map_err(|e| OutputError::ExecutionFailed {
        backend: "av".into(),
        reason: format!("GPU init failed: {e}"),
    })?;
    let mut av_runtime = SurfaceRuntime::new(gpu).map_err(|e| OutputError::ExecutionFailed {
        backend: "av".into(),
        reason: e.to_string(),
    })?;
    let mut av = LightingEnvSession::mount(
        &mut av_runtime,
        &pairs,
        &entry,
        SCENE3D_DEFAULT_PIXELS,
        eye,
        vp,
    )
    .map_err(|e| OutputError::ExecutionFailed {
        backend: "av".into(),
        reason: e,
    })?;
    av_runtime
        .frame(None, &Default::default())
        .map_err(|e| OutputError::ExecutionFailed {
            backend: "av".into(),
            reason: e.to_string(),
        })?;
    let (_, av_0, _, _) = av_runtime
        .capture(av.surface(), "av-initial")
        .ok_or_else(|| OutputError::ExecutionFailed {
            backend: "av".into(),
            reason: "missing AV initial captured frame".into(),
        })?;
    for msg in messages {
        av.send(&mut av_runtime, msg)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "av".into(),
                reason: e,
            })?;
    }
    av.advance(&mut av_runtime, advance_secs)
        .map_err(|e| OutputError::ExecutionFailed {
            backend: "av".into(),
            reason: e,
        })?;
    av_runtime
        .frame(None, &Default::default())
        .map_err(|e| OutputError::ExecutionFailed {
            backend: "av".into(),
            reason: e.to_string(),
        })?;
    let (_, av_1, _, _) = av_runtime.capture(av.surface(), "av-post").ok_or_else(|| {
        OutputError::ExecutionFailed {
            backend: "av".into(),
            reason: "missing AV post-event captured frame".into(),
        }
    })?;
    av.close(&mut av_runtime)
        .map_err(|e| OutputError::ExecutionFailed {
            backend: "av".into(),
            reason: e,
        })?;

    let mut ac = Scene3dColdRunner::open_ac(ac_output_dir)?;
    let ac_0 = ac.capture_png("ac-initial")?;
    for msg in messages {
        ac.send(msg)?;
    }
    ac.advance(advance_secs)?;
    let ac_1 = ac.capture_png("ac-post")?;
    let ac_manifest_hashes = ac.manifest.source_hashes.clone();
    ac.close()?;

    let mut a2r = Scene3dColdRunner::open_a2r(a2r_output_dir)?;
    let a2r_0 = a2r.capture_png("a2r-initial")?;
    for msg in messages {
        a2r.send(msg)?;
    }
    a2r.advance(advance_secs)?;
    let a2r_1 = a2r.capture_png("a2r-post")?;
    let a2r_manifest_hashes = a2r.manifest.source_hashes.clone();
    a2r.close()?;

    for (label, png) in [
        ("av_0", &av_0),
        ("av_1", &av_1),
        ("ac_0", &ac_0),
        ("ac_1", &ac_1),
        ("a2r_0", &a2r_0),
        ("a2r_1", &a2r_1),
    ] {
        check_non_blank_png(label, png)?;
    }

    let (_, initial_av_vs_ac_max_diff) =
        compare_png(&av_0, &ac_0).map_err(|e| OutputError::ExecutionFailed {
            backend: "parity".into(),
            reason: format!("compare_png av_0 vs ac_0: {e}"),
        })?;
    let (_, initial_av_vs_a2r_max_diff) =
        compare_png(&av_0, &a2r_0).map_err(|e| OutputError::ExecutionFailed {
            backend: "parity".into(),
            reason: format!("compare_png av_0 vs a2r_0: {e}"),
        })?;
    let (_, post_event_av_vs_ac_max_diff) =
        compare_png(&av_1, &ac_1).map_err(|e| OutputError::ExecutionFailed {
            backend: "parity".into(),
            reason: format!("compare_png av_1 vs ac_1: {e}"),
        })?;
    let (_, post_event_av_vs_a2r_max_diff) =
        compare_png(&av_1, &a2r_1).map_err(|e| OutputError::ExecutionFailed {
            backend: "parity".into(),
            reason: format!("compare_png av_1 vs a2r_1: {e}"),
        })?;
    let (_, initial_vs_post_event_diff) =
        compare_png(&av_0, &av_1).map_err(|e| OutputError::ExecutionFailed {
            backend: "parity".into(),
            reason: format!("compare_png av_0 vs av_1: {e}"),
        })?;

    for (label, diff) in [
        ("initial av vs ac", initial_av_vs_ac_max_diff),
        ("initial av vs a2r", initial_av_vs_a2r_max_diff),
        ("post-event av vs ac", post_event_av_vs_ac_max_diff),
        ("post-event av vs a2r", post_event_av_vs_a2r_max_diff),
    ] {
        if diff > max_channel_diff {
            return Err(OutputError::ExecutionFailed {
                backend: "parity".into(),
                reason: format!("{label} max diff {diff} exceeds tolerance {max_channel_diff}"),
            });
        }
    }
    if initial_vs_post_event_diff == 0 {
        return Err(OutputError::ExecutionFailed {
            backend: "parity".into(),
            reason: "initial and post-event GPU frames rendered identically; message had no visual effect".into(),
        });
    }

    if pkg.files != ac_manifest_hashes || pkg.files != a2r_manifest_hashes {
        return Err(OutputError::ExecutionFailed {
            backend: "parity".into(),
            reason: "source hash mismatch across AV/AC/A2R manifests".into(),
        });
    }

    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let av_sha = sha256_hex(&av_0);
    let ac_sha = sha256_hex(&ac_0);
    let a2r_sha = sha256_hex(&a2r_0);

    let records = vec![
        BackendRunRecord {
            project_id: pkg.project_id.clone(),
            backend: "av".into(),
            source_hashes: pkg.files.clone(),
            uses_av_fallback: false,
            oracle_summary: format!("AV GPU frame parity reference sha256={av_sha}"),
            platform: platform.clone(),
        },
        BackendRunRecord {
            project_id: pkg.project_id.clone(),
            backend: "ac".into(),
            source_hashes: ac_manifest_hashes,
            uses_av_fallback: false,
            oracle_summary: format!(
                "Cold AC Scene3d max_diff_init={initial_av_vs_ac_max_diff}, max_diff_post={post_event_av_vs_ac_max_diff}"
            ),
            platform: platform.clone(),
        },
        BackendRunRecord {
            project_id: pkg.project_id,
            backend: "a2r".into(),
            source_hashes: a2r_manifest_hashes,
            uses_av_fallback: false,
            oracle_summary: format!(
                "Cold A2R Scene3d max_diff_init={initial_av_vs_a2r_max_diff}, max_diff_post={post_event_av_vs_a2r_max_diff}"
            ),
            platform: platform.clone(),
        },
    ];

    Ok(Scene3dParityReport {
        format: THREE_BACKEND_RECEIPT_FORMAT.into(),
        platform,
        initial_av_vs_ac_max_diff,
        initial_av_vs_a2r_max_diff,
        post_event_av_vs_ac_max_diff,
        post_event_av_vs_a2r_max_diff,
        initial_vs_post_event_diff,
        av_initial_sha256: av_sha,
        ac_initial_sha256: ac_sha,
        a2r_initial_sha256: a2r_sha,
        av_status: PhaseStatus::Passed {
            details: "Scene3d AV GPU baseline rendered before and after messages".into(),
        },
        ac_status: PhaseStatus::Passed {
            details: format!(
                "Scene3d AC cold output parity passed (max channel diff <= {max_channel_diff})"
            ),
        },
        a2r_status: PhaseStatus::Passed {
            details: format!(
                "Scene3d A2R cold output parity passed (max channel diff <= {max_channel_diff})"
            ),
        },
        records,
    })
}
