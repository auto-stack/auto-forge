use crate::gate::GateError;
use crate::request::{
    atomic_stage_and_publish, load_verified_package_sources, OutputBackend, OutputError,
    OutputManifest, OutputRequest, ProductShape,
};
use crate::scene3d::{scene3d_default_vp, SCENE3D_DEFAULT_EYE, SCENE3D_DEFAULT_PIXELS};
use ace_core::source::age_h0::LegacyWidgetAlias;
use ace_core::source::age_package::{
    checked_scene_instances, compile_age_package, AgePackageDescription, AgeRowLayer,
    AgeSceneValue, CheckedSceneInstance,
};
use ace_core::source::packages::{PackageModuleInput, PACKAGES_CAPABILITY};
use ace_native::acmod::AcmodEntryKind;
use ace_native::acmod_load::{parse_receipt, verify, LoadedModule, Receipt};
use autographics_auto_driver::ac_asset::{AcAssetGuest, AcAssetModule};
use autographics_auto_driver::authoring::document::Layer;
use autographics_auto_driver::authoring::gfx_host_arms::{HostRow, NeutralGfxHost};
use autographics_auto_driver::lighting_env_scene::PreparedLightingEnv;
use forge_runtime::topdown::discover_2d_components;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

static ENV_GUARD: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize)]
struct AcWidgetBundleIndex {
    stem: String,
    dll_file: String,
    receipt_file: String,
    text_thunks: Vec<String>,
}

pub fn build_ac_output(req: &OutputRequest) -> Result<OutputManifest, OutputError> {
    if req.backend != OutputBackend::Ac {
        return Err(OutputError::BuildFailed {
            backend: req.backend.as_str().into(),
            reason: "build_ac_output requires OutputBackend::Ac".into(),
        });
    }
    let (pkg_manifest, sources, shape) = load_verified_package_sources(req)?;
    let opt_text_lib = req
        .ac_text_runtime_lib
        .as_ref()
        .filter(|p| p.is_file())
        .cloned();
    let require_text_lib = || -> Result<PathBuf, OutputError> {
        opt_text_lib.clone().ok_or_else(|| {
            OutputError::Gate(GateError::MissingTool(
                "ACE_TEXT_RUNTIME_LIB (ac_text_runtime.lib)".into(),
            ))
        })
    };
    if shape != ProductShape::Scene3d {
        let _ = require_text_lib()?;
    }
    let asset_licenses: BTreeMap<String, String> = pkg_manifest
        .assets
        .iter()
        .map(|(k, v)| (k.clone(), v.license.clone()))
        .collect();

    atomic_stage_and_publish(req, |stage| {
        match shape {
            ProductShape::WidgetApp => {
                let text_lib = require_text_lib()?;
                let (rel_path, source) =
                    sources
                        .iter()
                        .next()
                        .ok_or_else(|| OutputError::BuildFailed {
                            backend: "ac".into(),
                            reason: "widget project contains no .at file".into(),
                        })?;
                let caps = vec![
                    PACKAGES_CAPABILITY.to_string(),
                    "ac.runtime.text.v1".to_string(),
                ];
                let product = ace_native::acmod::build_root(
                    source,
                    rel_path,
                    LegacyWidgetAlias::Accept,
                    &caps,
                    stage,
                    std::slice::from_ref(&text_lib),
                )
                .map_err(|e| OutputError::BuildFailed {
                    backend: "ac".into(),
                    reason: e.to_string(),
                })?;

                let stem = Path::new(rel_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("app")
                    .to_string();
                let raw_json: serde_json::Value = serde_json::from_str(&product.receipt_json)?;
                let mut text_thunks = Vec::new();
                if let Some(arr) = raw_json.get("entries").and_then(|v| v.as_array()) {
                    for e in arr {
                        if e.get("kind").and_then(|v| v.as_str()) == Some("text") {
                            if let Some(thunk) = e.get("thunk").and_then(|v| v.as_str()) {
                                text_thunks.push(thunk.to_string());
                            }
                        }
                    }
                }
                let index = AcWidgetBundleIndex {
                    stem: stem.clone(),
                    dll_file: format!("{stem}.acmod.dll"),
                    receipt_file: format!("{stem}.acmod.json"),
                    text_thunks,
                };
                fs::write(
                    stage.join("ac-widget-index.json"),
                    serde_json::to_vec_pretty(&index)?,
                )?;
                cleanup_ac_intermediates(stage)?;

                Ok(OutputManifest {
                    format: "forge.output-product/1".into(),
                    project_id: pkg_manifest.project_id.clone(),
                    publisher_id: pkg_manifest.publisher_id.clone(),
                    revision_seq: pkg_manifest.revision_seq,
                    backend: OutputBackend::Ac,
                    shape,
                    abi: "ac.mod/1".into(),
                    uses_av_fallback: false,
                    sdk_version: pkg_manifest.sdk_version.clone(),
                    runtime_precondition:
                        "Cold native ac.mod/1 machine DLLs; no AutoVM, no Forge, no network.".into(),
                    source_hashes: pkg_manifest.files.clone(),
                    asset_licenses: asset_licenses.clone(),
                    entry_module: rel_path.clone(),
                })
            }
            ProductShape::Topdown2d => {
                let text_lib = require_text_lib()?;
                let pairs = topdown_source_pairs(&sources);
                let (desc, discovered) = compile_and_discover_2d(&pairs)?;
                let has_atlas_hook = pairs.iter().any(|(id, src)| {
                    id == &discovered.scene_mod_id && src.contains("fn load_atlas")
                });
                let _lock = ENV_GUARD.lock().unwrap();
                let prev_text_lib = std::env::var_os("ACE_TEXT_RUNTIME_LIB");
                std::env::set_var("ACE_TEXT_RUNTIME_LIB", &text_lib);

                let res = (|| -> Result<(), OutputError> {
                    let scout_mod = AcAssetModule::build_topdown(
                        pairs.clone(),
                        &discovered.scene_mod_id,
                        Some(&discovered.scene_node),
                        &stage.join("scout"),
                        if has_atlas_hook {
                            Some("load_atlas")
                        } else {
                            None
                        },
                    )
                    .map_err(|e| OutputError::BuildFailed {
                        backend: "ac".into(),
                        reason: e.to_string(),
                    })?;
                    let scout_guest =
                        AcAssetGuest::open_topdown(scout_mod, &req.source_package_dir, &desc)
                            .map_err(|e| OutputError::BuildFailed {
                                backend: "ac".into(),
                                reason: e.to_string(),
                            })?;
                    drop(scout_guest);

                    if let (Some(t_mod), Some(t_node)) =
                        (&discovered.target_mod_id, &discovered.target_node)
                    {
                        let target_pairs: Vec<(String, String)> = pairs
                            .iter()
                            .filter(|(id, _)| id == t_mod)
                            .cloned()
                            .collect();
                        let t_pairs = if target_pairs.is_empty() {
                            pairs.clone()
                        } else {
                            target_pairs
                        };
                        let lantern_mod = AcAssetModule::build_topdown(
                            t_pairs,
                            t_mod,
                            Some(t_node),
                            &stage.join("lantern"),
                            None,
                        )
                        .map_err(|e| OutputError::BuildFailed {
                            backend: "ac".into(),
                            reason: e.to_string(),
                        })?;
                        let lantern_guest =
                            AcAssetGuest::open_topdown(lantern_mod, &req.source_package_dir, &desc)
                                .map_err(|e| OutputError::BuildFailed {
                                    backend: "ac".into(),
                                    reason: e.to_string(),
                                })?;
                        drop(lantern_guest);
                    }
                    Ok(())
                })();

                match prev_text_lib {
                    Some(v) => std::env::set_var("ACE_TEXT_RUNTIME_LIB", v),
                    None => std::env::remove_var("ACE_TEXT_RUNTIME_LIB"),
                }
                res?;

                // Copy authorized assets and source modules needed by Topdown cold loader.
                for rel in pkg_manifest.assets.keys() {
                    let dst = stage.join(rel);
                    if let Some(p) = dst.parent() {
                        fs::create_dir_all(p)?;
                    }
                    fs::copy(req.source_package_dir.join(rel), dst)?;
                }
                for rel in pkg_manifest.files.keys() {
                    let dst = stage.join(rel);
                    if let Some(p) = dst.parent() {
                        fs::create_dir_all(p)?;
                    }
                    fs::copy(req.source_package_dir.join(rel), dst)?;
                }
                cleanup_ac_intermediates(stage)?;

                Ok(OutputManifest {
                    format: "forge.output-product/1".into(),
                    project_id: pkg_manifest.project_id.clone(),
                    publisher_id: pkg_manifest.publisher_id.clone(),
                    revision_seq: pkg_manifest.revision_seq,
                    backend: OutputBackend::Ac,
                    shape,
                    abi: "ac.mod/1".into(),
                    uses_av_fallback: false,
                    sdk_version: pkg_manifest.sdk_version.clone(),
                    runtime_precondition:
                        "Cold AC Topdown2D ac.mod/1 native DLLs + NeutralGfxHost; zero AutoVM."
                            .into(),
                    source_hashes: pkg_manifest.files.clone(),
                    asset_licenses: asset_licenses.clone(),
                    entry_module: "src/main.at".into(),
                })
            }
            ProductShape::Scene3d => {
                let scene = crate::project_scene::descriptor(&sources)?;
                let pairs = scene.modules();
                let entry = scene.entry.clone();
                let _lock = ENV_GUARD.lock().unwrap();
                let prev_text_lib = std::env::var_os("ACE_TEXT_RUNTIME_LIB");
                if let Some(lib) = &opt_text_lib {
                    std::env::set_var("ACE_TEXT_RUNTIME_LIB", lib);
                }
                let eye = Vec3::from_array(SCENE3D_DEFAULT_EYE);
                let vp = scene3d_default_vp(SCENE3D_DEFAULT_PIXELS, SCENE3D_DEFAULT_EYE);
                let prep_res = PreparedLightingEnv::prepare_ac(
                    &pairs,
                    &entry,
                    &stage.join("scene3d"),
                    SCENE3D_DEFAULT_PIXELS,
                    eye,
                    vp,
                );
                match prev_text_lib {
                    Some(v) => std::env::set_var("ACE_TEXT_RUNTIME_LIB", v),
                    None => std::env::remove_var("ACE_TEXT_RUNTIME_LIB"),
                }
                prep_res.map_err(|e| OutputError::BuildFailed {
                    backend: "ac".into(),
                    reason: e,
                })?;

                for rel in pkg_manifest.assets.keys() {
                    let dst = stage.join(rel);
                    if let Some(p) = dst.parent() {
                        fs::create_dir_all(p)?;
                    }
                    fs::copy(req.source_package_dir.join(rel), dst)?;
                }
                fs::write(
                    stage.join(crate::scene3d_runtime::DESCRIPTOR),
                    scene.encode().map_err(|reason| OutputError::BuildFailed {
                        backend: "ac".into(),
                        reason,
                    })?,
                )?;
                cleanup_ac_intermediates(stage)?;

                Ok(OutputManifest {
                    format: "forge.output-product/1".into(),
                    project_id: pkg_manifest.project_id.clone(),
                    publisher_id: pkg_manifest.publisher_id.clone(),
                    revision_seq: pkg_manifest.revision_seq,
                    backend: OutputBackend::Ac,
                    shape,
                    abi: "ac.mod/1".into(),
                    uses_av_fallback: false,
                    sdk_version: pkg_manifest.sdk_version.clone(),
                    runtime_precondition:
                        "Cold AC Scene3d ac.mod/1 native module + agp::render3d; zero AutoVM."
                            .into(),
                    source_hashes: pkg_manifest.files.clone(),
                    asset_licenses: asset_licenses.clone(),
                    entry_module: crate::scene3d_runtime::DESCRIPTOR.into(),
                })
            }
        }
    })
}

pub struct AcWidgetRunner {
    receipt: Receipt,
    index: AcWidgetBundleIndex,
    module: LoadedModule,
    root: Mutex<Vec<u64>>,
    state_release_entry: String,
    pub manifest: OutputManifest,
}

impl Drop for AcWidgetRunner {
    fn drop(&mut self) {
        if let Ok(sym) = self.module.symbol(&self.state_release_entry) {
            if let Ok(mut root) = self.root.lock() {
                let release: unsafe extern "C" fn(i64) -> i32 =
                    unsafe { std::mem::transmute(sym.address()) };
                let _ = unsafe { release(root.as_mut_ptr() as i64) };
            }
        }
    }
}

impl AcWidgetRunner {
    pub fn load_cold(output_root: &Path) -> Result<Self, OutputError> {
        let manifest: OutputManifest = serde_json::from_str(&fs::read_to_string(
            output_root.join("output-manifest.json"),
        )?)?;
        if manifest.backend != OutputBackend::Ac || manifest.uses_av_fallback {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: "output manifest is not an AC machine-code artifact".into(),
            });
        }
        let index: AcWidgetBundleIndex = serde_json::from_str(&fs::read_to_string(
            output_root.join("ac-widget-index.json"),
        )?)?;
        let receipt_str = fs::read_to_string(output_root.join(&index.receipt_file))?;
        let receipt = parse_receipt(&receipt_str).map_err(|e| OutputError::ExecutionFailed {
            backend: "ac".into(),
            reason: e.to_string(),
        })?;
        let state = receipt
            .state
            .as_ref()
            .filter(|_| receipt.state_mode == ace_native::acmod_load::STATE_MODE_ROOT)
            .ok_or_else(|| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: "AC widget receipt missing state-root metadata".into(),
            })?
            .clone();
        if state.align as usize > std::mem::align_of::<u64>() {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: "AC state root alignment exceeds u64 carrier".into(),
            });
        }
        let dll_path = output_root.join(&index.dll_file);
        let dll_bytes = fs::read(&dll_path)?;
        verify(&receipt, &dll_bytes).map_err(|e| OutputError::ExecutionFailed {
            backend: "ac".into(),
            reason: e.to_string(),
        })?;
        let module =
            LoadedModule::load(&dll_path, &receipt).map_err(|e| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: e.to_string(),
            })?;
        let size_sym =
            module
                .symbol(&state.size_entry)
                .map_err(|e| OutputError::ExecutionFailed {
                    backend: "ac".into(),
                    reason: e.to_string(),
                })?;
        let size_fn: unsafe extern "C" fn() -> i32 =
            unsafe { std::mem::transmute(size_sym.address()) };
        let reported_size = unsafe { size_fn() };
        if reported_size < 0 || reported_size as u32 != state.size {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: format!(
                    "AC state size mismatch: receipt={}, reported={reported_size}",
                    state.size
                ),
            });
        }
        let root = Mutex::new(vec![0u64; (state.size as usize).div_ceil(8)]);

        let runner = Self {
            receipt,
            index,
            module,
            root,
            state_release_entry: state.release_entry,
            manifest,
        };
        runner.call_init()?;
        Ok(runner)
    }

    fn call_init(&self) -> Result<(), OutputError> {
        let init_entry = self
            .receipt
            .entries
            .iter()
            .find(|e| e.kind == AcmodEntryKind::Init)
            .ok_or_else(|| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: "AC module missing init entry".into(),
            })?;
        let sym =
            self.module
                .symbol(&init_entry.symbol)
                .map_err(|e| OutputError::ExecutionFailed {
                    backend: "ac".into(),
                    reason: e.to_string(),
                })?;
        let mut root = self.root.lock().unwrap();
        let func: unsafe extern "C" fn(i64) -> i32 = unsafe { std::mem::transmute(sym.address()) };
        let rc = unsafe { func(root.as_mut_ptr() as i64) };
        if rc != 0 {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: format!("AC init returned {rc}"),
            });
        }
        Ok(())
    }

    pub fn dispatch(&self, msg: &str) -> Result<(), OutputError> {
        let entry = self
            .receipt
            .entries
            .iter()
            .find(|e| e.kind == AcmodEntryKind::Handler && e.message.as_deref() == Some(msg))
            .ok_or_else(|| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: format!("AC module has no handler `{msg}`"),
            })?;
        let sym = self
            .module
            .symbol(&entry.symbol)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: e.to_string(),
            })?;
        let mut root = self.root.lock().unwrap();
        let func: unsafe extern "C" fn(i64) -> i32 = unsafe { std::mem::transmute(sym.address()) };
        let rc = unsafe { func(root.as_mut_ptr() as i64) };
        if rc != 0 {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: format!("AC handler `{msg}` returned {rc}"),
            });
        }
        Ok(())
    }

    fn read_scalar_cell(&self, name: &str) -> Result<([u8; 8], i32), OutputError> {
        let cell = self
            .receipt
            .cells
            .iter()
            .find(|c| c.name == name)
            .ok_or_else(|| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: format!("AC cell `{name}` not found"),
            })?;
        let sym = self
            .module
            .symbol(&cell.symbol)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: e.to_string(),
            })?;
        let mut root = self.root.lock().unwrap();
        let func: unsafe extern "C" fn(i64, *mut u8, i32, *mut i32) -> i32 =
            unsafe { std::mem::transmute(sym.address()) };
        let mut out = [0u8; 8];
        let mut status = 0i32;
        let written = unsafe {
            func(
                root.as_mut_ptr() as i64,
                out.as_mut_ptr(),
                out.len() as i32,
                &mut status,
            )
        };
        if status != 0 || written < 0 {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: format!("AC cell `{name}` read failed: written={written}, status={status}"),
            });
        }
        Ok((out, written))
    }

    pub fn read_i32(&self, name: &str) -> Result<i32, OutputError> {
        let (out, written) = self.read_scalar_cell(name)?;
        if written < 4 {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: format!("AC cell `{name}` returned {written} bytes for i32"),
            });
        }
        Ok(i32::from_le_bytes([out[0], out[1], out[2], out[3]]))
    }

    pub fn read_bool(&self, name: &str) -> Result<bool, OutputError> {
        let (out, written) = self.read_scalar_cell(name)?;
        if written < 1 {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: format!("AC cell `{name}` returned {written} bytes for bool"),
            });
        }
        Ok(out[0] != 0)
    }

    pub fn read_texts(&self) -> Result<Vec<String>, OutputError> {
        let mut root = self.root.lock().unwrap();
        let root_ptr = root.as_mut_ptr() as i64;
        let mut out = Vec::with_capacity(self.index.text_thunks.len());
        for thunk_sym in &self.index.text_thunks {
            let sym = self
                .module
                .symbol(thunk_sym)
                .map_err(|e| OutputError::ExecutionFailed {
                    backend: "ac".into(),
                    reason: e.to_string(),
                })?;
            let func: unsafe extern "C" fn(i64, *mut u8, i32) -> i32 =
                unsafe { std::mem::transmute(sym.address()) };
            let mut buf = vec![0u8; 512];
            let mut len = unsafe { func(root_ptr, buf.as_mut_ptr(), buf.len() as i32) };
            if len < 0 && len > i32::MIN / 2 {
                let needed = (-len) as usize + 16;
                buf.resize(needed, 0);
                len = unsafe { func(root_ptr, buf.as_mut_ptr(), buf.len() as i32) };
            }
            if len < 0 {
                return Err(OutputError::ExecutionFailed {
                    backend: "ac".into(),
                    reason: format!("AC text thunk `{thunk_sym}` failed with {len}"),
                });
            }
            buf.truncate(len as usize);
            out.push(String::from_utf8_lossy(&buf).into_owned());
        }
        Ok(out)
    }
}

pub struct AcTopdownRunner {
    pub manifest: OutputManifest,
    guest: AcAssetGuest,
    lantern_module: Option<Rc<AcAssetModule>>,
    lantern_dir: PathBuf,
    desc: AgePackageDescription,
    instances: Vec<CheckedSceneInstance>,
    host_rows: Vec<HostRow>,
    delivered: Vec<usize>,
}

impl AcTopdownRunner {
    pub fn load_cold(output_root: &Path) -> Result<Self, OutputError> {
        let manifest: OutputManifest = serde_json::from_str(&fs::read_to_string(
            output_root.join("output-manifest.json"),
        )?)?;
        if manifest.backend != OutputBackend::Ac || manifest.uses_av_fallback {
            return Err(OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: "output manifest is not AC".into(),
            });
        }
        let mut sources = BTreeMap::new();
        for rel in manifest.source_hashes.keys() {
            sources.insert(rel.clone(), fs::read_to_string(output_root.join(rel))?);
        }
        let pairs = topdown_source_pairs(&sources);
        let (desc, discovered) = compile_and_discover_2d(&pairs)?;
        let host_rows = extract_host_rows(&desc, &discovered.scene_node)?;
        let instances =
            checked_scene_instances(&desc, &discovered.scene_module, &discovered.scene_node)
                .unwrap_or_default();

        let scout_mod = AcAssetModule::load_topdown(
            pairs.clone(),
            &discovered.scene_mod_id,
            &output_root.join("scout"),
        )
        .map_err(|e| OutputError::ExecutionFailed {
            backend: "ac".into(),
            reason: e.to_string(),
        })?;
        let lantern_dir = output_root.to_path_buf();
        let lantern_module = if let Some(t_mod) = discovered.target_mod_id.as_deref() {
            let lantern_stage = output_root.join("lantern");
            if lantern_stage.exists() {
                let target_pairs: Vec<(String, String)> = pairs
                    .iter()
                    .filter(|(id, _)| id == t_mod)
                    .cloned()
                    .collect();
                let t_pairs = if target_pairs.is_empty() {
                    pairs
                } else {
                    target_pairs
                };
                Some(
                    AcAssetModule::load_topdown(t_pairs, t_mod, &lantern_stage).map_err(|e| {
                        OutputError::ExecutionFailed {
                            backend: "ac".into(),
                            reason: e.to_string(),
                        }
                    })?,
                )
            } else {
                None
            }
        } else {
            None
        };

        let guest = AcAssetGuest::open_topdown(scout_mod, output_root, &desc).map_err(|e| {
            OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: e.to_string(),
            }
        })?;

        Ok(Self {
            manifest,
            guest,
            lantern_module,
            lantern_dir,
            desc,
            instances,
            host_rows,
            delivered: Vec::new(),
        })
    }

    pub fn load_atlas_bytes(&mut self) -> Result<i32, OutputError> {
        let host = NeutralGfxHost::new(self.host_rows.clone(), &self.lantern_dir);
        self.guest
            .run_graphics_hook_i32(Some(Box::new(host)))
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: e.to_string(),
            })
    }

    pub fn tick(&mut self, space: i32, x: f32, y: f32, dt: f32) -> Result<[f32; 2], OutputError> {
        let mut host = NeutralGfxHost::new(self.host_rows.clone(), &self.lantern_dir);
        host.set_input(space, x, y, false);
        host.set_dt(dt);
        let shared = std::sync::Arc::new(std::sync::Mutex::new(host));
        let proxy = SharedNeutralHost {
            inner: std::sync::Arc::clone(&shared),
            instances: self.instances.clone(),
        };
        let deliveries_handle = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let proxy = CaptureDeliveriesHost {
            base: proxy,
            out: std::sync::Arc::clone(&deliveries_handle),
        };
        self.guest
            .tick_with_graphics(Box::new(proxy))
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: e.to_string(),
            })?;
        self.host_rows = shared.lock().unwrap().rows().to_vec();
        Ok(self.host_rows.get(1).map(|r| r.world).unwrap_or([0.0, 0.0]))
    }

    pub fn route_touch(&mut self, dt: f32) -> Result<(), OutputError> {
        let mut host = NeutralGfxHost::new(self.host_rows.clone(), &self.lantern_dir);
        host.set_dt(dt);
        let shared = std::sync::Arc::new(std::sync::Mutex::new(host));
        let base = SharedNeutralHost {
            inner: std::sync::Arc::clone(&shared),
            instances: self.instances.clone(),
        };
        let deliveries_handle = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let proxy = CaptureDeliveriesHost {
            base,
            out: std::sync::Arc::clone(&deliveries_handle),
        };
        self.guest
            .dispatch_message_with_graphics("RouteTouch", Some(Box::new(proxy)))
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "ac".into(),
                reason: e.to_string(),
            })?;
        self.host_rows = shared.lock().unwrap().rows().to_vec();
        self.delivered
            .extend(deliveries_handle.lock().unwrap().iter().copied());
        Ok(())
    }

    pub fn lantern_hits(&self) -> Result<[i64; 2], OutputError> {
        let Some(ref lantern_module) = self.lantern_module else {
            return Ok([0, 0]);
        };
        let mut g0 =
            AcAssetGuest::open_topdown(Rc::clone(lantern_module), &self.lantern_dir, &self.desc)
                .map_err(|e| OutputError::ExecutionFailed {
                    backend: "ac".into(),
                    reason: e.to_string(),
                })?;
        let mut g1 =
            AcAssetGuest::open_topdown(Rc::clone(lantern_module), &self.lantern_dir, &self.desc)
                .map_err(|e| OutputError::ExecutionFailed {
                    backend: "ac".into(),
                    reason: e.to_string(),
                })?;
        for &inst in &self.delivered {
            match inst {
                0 => g0
                    .dispatch_message_with_graphics("Touch", None)
                    .map_err(|e| OutputError::ExecutionFailed {
                        backend: "ac".into(),
                        reason: e.to_string(),
                    })?,
                1 => g1
                    .dispatch_message_with_graphics("Touch", None)
                    .map_err(|e| OutputError::ExecutionFailed {
                        backend: "ac".into(),
                        reason: e.to_string(),
                    })?,
                _ => {}
            }
        }
        let h0 = g0.read_i32("hits").unwrap_or(0) as i64;
        let h1 = g1.read_i32("hits").unwrap_or(0) as i64;
        Ok([h0, h1])
    }
}

pub(crate) fn topdown_source_pairs(sources: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = sources
        .iter()
        .filter(|(k, _)| k.ends_with(".at") && k.as_str() != "pac.at" && !k.ends_with("/pac.at"))
        .map(|(k, v)| {
            let id = Path::new(k)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("main")
                .to_string();
            (id, v.clone())
        })
        .collect();
    pairs.sort_by_key(|(id, _)| match id.as_str() {
        "resources" => (0, String::new()),
        "target" => (1, String::new()),
        "main" => (2, String::new()),
        other => (3, other.to_string()),
    });
    pairs
}

pub(crate) fn topdown_entry_mod_id(pairs: &[(String, String)]) -> String {
    if pairs.iter().any(|(id, _)| id == "main") {
        "main".to_string()
    } else if pairs.iter().any(|(id, _)| id == "app") {
        "app".to_string()
    } else {
        pairs
            .last()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| "main".to_string())
    }
}

pub(crate) fn compile_and_discover_2d(
    pairs: &[(String, String)],
) -> Result<
    (
        AgePackageDescription,
        forge_runtime::topdown::Discovered2dComponents,
    ),
    OutputError,
> {
    let entry_mod_id = topdown_entry_mod_id(pairs);
    let desc = compile_topdown_desc(pairs)?;
    let discovered = discover_2d_components(&desc, "app", &entry_mod_id).ok_or_else(|| {
        OutputError::ExecutionFailed {
            backend: "topdown".into(),
            reason: "no 2D scene component found in project".into(),
        }
    })?;
    Ok((desc, discovered))
}

pub(crate) fn compile_topdown_desc(
    pairs: &[(String, String)],
) -> Result<AgePackageDescription, OutputError> {
    let entry_mod_id = topdown_entry_mod_id(pairs);
    let inputs: Vec<PackageModuleInput> = pairs
        .iter()
        .map(|(id, source)| PackageModuleInput {
            package: "app".into(),
            version: "1.0.0".into(),
            id: id.clone(),
            source: source.clone(),
            provider: None,
        })
        .collect();
    let caps = vec![
        PACKAGES_CAPABILITY.into(),
        "ac.runtime.text.v1".into(),
        "age.gfx.2d.v1".into(),
    ];
    let entry_path = format!("app::{entry_mod_id}");
    let compiled = compile_age_package(&inputs, &entry_path, LegacyWidgetAlias::Reject, &caps)
        .map_err(|ds| OutputError::ExecutionFailed {
            backend: "topdown".into(),
            reason: ds
                .iter()
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect::<Vec<_>>()
                .join("; "),
        })?;
    Ok(compiled.description)
}

pub(crate) fn extract_host_rows(
    desc: &AgePackageDescription,
    node: &str,
) -> Result<Vec<HostRow>, OutputError> {
    let comp = desc
        .components
        .iter()
        .find(|c| c.name == node)
        .ok_or_else(|| OutputError::ExecutionFailed {
            backend: "topdown".into(),
            reason: format!("component `{node}` missing"),
        })?;
    comp.scene
        .iter()
        .enumerate()
        .map(|(ordinal, row)| {
            let floats = |key: &str| -> Option<Vec<f32>> {
                row.cpu.iter().find(|(k, _)| k == key).and_then(|(_, v)| {
                    if let AgeSceneValue::Floats(f) = v {
                        Some(f.clone())
                    } else {
                        None
                    }
                })
            };
            let pos = floats("position").unwrap_or_else(|| vec![0.0, 0.0]);
            let size = floats("size").unwrap_or_else(|| vec![1.0, 1.0]);
            let visible = row
                .cpu
                .iter()
                .find(|(k, _)| k == "visible")
                .map(|(_, v)| matches!(v, AgeSceneValue::Bool(true)))
                .unwrap_or(true);
            let layer = match row.layer {
                Some(AgeRowLayer::RenderOnly) => Layer::RenderOnly,
                None => Layer::Collision,
            };
            Ok(HostRow {
                ordinal,
                world: [pos[0], pos[1]],
                half: [size[0] * 0.5, size[1] * 0.5],
                layer,
                visible,
            })
        })
        .collect()
}

pub(crate) struct SharedNeutralHost {
    pub inner: std::sync::Arc<std::sync::Mutex<NeutralGfxHost>>,
    pub instances: Vec<CheckedSceneInstance>,
}

pub(crate) struct CaptureDeliveriesHost {
    pub base: SharedNeutralHost,
    pub out: std::sync::Arc<std::sync::Mutex<Vec<usize>>>,
}

impl CaptureDeliveriesHost {
    fn handle_instance_dispatch(
        &self,
        args: &[ace_av_core::contract::Value],
    ) -> Result<ace_av::age_gfx::AgeGfxReturn, ace_av::age_gfx::AgeGfxFault> {
        let [ace_av_core::contract::Value::I32(row_id), _msg_val] = args else {
            return Err(ace_av::age_gfx::AgeGfxFault::new(
                "bad-args",
                "instance.dispatch expects (i32, str)",
            ));
        };
        let inst = self
            .base
            .instances
            .iter()
            .find(|i| i.row_ordinal == *row_id)
            .ok_or_else(|| {
                ace_av::age_gfx::AgeGfxFault::new(
                    "not-an-instance",
                    format!("row {row_id} is not an instance"),
                )
            })?;
        self.out.lock().unwrap().push(inst.instance_index);
        Ok(ace_av::age_gfx::AgeGfxReturn::Scalar(
            ace_av_core::contract::Value::I32(1),
        ))
    }
}

impl ace_av::age_gfx::AgeGfxHost for CaptureDeliveriesHost {
    fn dispatch(
        &mut self,
        symbol: &str,
        args: &[ace_av_core::contract::Value],
    ) -> Result<ace_av::age_gfx::AgeGfxReturn, ace_av::age_gfx::AgeGfxFault> {
        if symbol == ace_core::source::age_resources::INSTANCE_DISPATCH_SYMBOL {
            return self.handle_instance_dispatch(args);
        }
        self.base.inner.lock().unwrap().dispatch(symbol, args)
    }

    fn dispatch_with_ctx(
        &mut self,
        symbol: &str,
        args: &[ace_av_core::contract::Value],
        ctx: &ace_av::age_gfx::AgeGfxCall<'_>,
    ) -> Result<ace_av::age_gfx::AgeGfxReturn, ace_av::age_gfx::AgeGfxFault> {
        if symbol == ace_core::source::age_resources::INSTANCE_DISPATCH_SYMBOL {
            return self.handle_instance_dispatch(args);
        }
        self.base
            .inner
            .lock()
            .unwrap()
            .dispatch_with_ctx(symbol, args, ctx)
    }
}

fn cleanup_ac_intermediates(dir: &Path) -> Result<(), OutputError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(".link-") {
                let _ = fs::remove_dir_all(&path);
            } else {
                cleanup_ac_intermediates(&path)?;
            }
        }
    }
    Ok(())
}
