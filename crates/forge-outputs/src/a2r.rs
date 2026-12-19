use crate::ac::{
    compile_and_discover_2d, extract_host_rows, topdown_source_pairs, CaptureDeliveriesHost,
    SharedNeutralHost,
};
use crate::gate::GateError;
use crate::request::{
    atomic_stage_and_publish, load_verified_package_sources, OutputBackend, OutputError,
    OutputManifest, OutputRequest, ProductShape,
};
use crate::scene3d::{scene3d_default_vp, SCENE3D_DEFAULT_EYE, SCENE3D_DEFAULT_PIXELS};
use ace_core::source::age_component::compile_component_event_program_allow_stateless;
use ace_core::source::age_h0::LegacyWidgetAlias;
use ace_core::source::age_package::{checked_scene_instances, CheckedSceneInstance};
use ace_core::source::packages::PACKAGES_CAPABILITY;
use autographics_auto_driver::a2r_asset::{A2rAssetGuest, A2rAssetModule};
use autographics_auto_driver::authoring::gfx_host_arms::{HostRow, NeutralGfxHost};
use autographics_auto_driver::lighting_env_scene::PreparedLightingEnv;
use forge_project::model::sha256_hex;
use glam::Vec3;
use libloading::Library;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::Mutex;

static RUSTC_ENV_GUARD: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize)]
struct A2rEntryMeta {
    kind: String,
    msg: Option<String>,
    symbol: String,
    thunk: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct A2rCellMeta {
    name: String,
    spelling: String,
    width: u32,
    symbol: String,
    str_cell: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct A2rWidgetBundleIndex {
    stem: String,
    dll_file: String,
    dll_sha256: String,
    entries: Vec<A2rEntryMeta>,
    cells: Vec<A2rCellMeta>,
}

pub fn build_a2r_output(req: &OutputRequest) -> Result<OutputManifest, OutputError> {
    if req.backend != OutputBackend::A2r {
        return Err(OutputError::BuildFailed {
            backend: req.backend.as_str().into(),
            reason: "build_a2r_output requires OutputBackend::A2r".into(),
        });
    }

    let rustc_bin = resolve_rustc_binary(req.rustc_path.as_ref())?;
    let (pkg_manifest, sources, shape) = load_verified_package_sources(req)?;
    let asset_licenses: BTreeMap<String, String> = pkg_manifest
        .assets
        .iter()
        .map(|(k, v)| (k.clone(), v.license.clone()))
        .collect();

    atomic_stage_and_publish(req, |stage| {
        match shape {
            ProductShape::WidgetApp => {
                let (rel_path, source) =
                    sources
                        .iter()
                        .next()
                        .ok_or_else(|| OutputError::BuildFailed {
                            backend: "a2r".into(),
                            reason: "widget project contains no .at file".into(),
                        })?;
                let caps = vec![
                    PACKAGES_CAPABILITY.to_string(),
                    "ac.runtime.text.v1".to_string(),
                ];
                let program = compile_component_event_program_allow_stateless(
                    source,
                    rel_path,
                    LegacyWidgetAlias::Accept,
                    &caps,
                    None,
                    true,
                )
                .map_err(|diags| OutputError::BuildFailed {
                    backend: "a2r".into(),
                    reason: diags
                        .iter()
                        .map(|d| format!("{}: {}", d.code, d.message))
                        .collect::<Vec<_>>()
                        .join("; "),
                })?;

                let source_sha = sha256_hex(source.as_bytes());
                let input_hash = pkg_manifest
                    .files
                    .get(rel_path)
                    .cloned()
                    .unwrap_or_else(|| source_sha.clone());
                let assembled = ace_a2x_rust::module::assemble_event_program_module(
                    &program,
                    &source_sha,
                    &input_hash,
                )
                .map_err(|e| OutputError::BuildFailed {
                    backend: "a2r".into(),
                    reason: format!("{e:?}"),
                })?;

                let stem = Path::new(rel_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("app")
                    .to_string();

                // Compile generated Rust outside `stage` so `.rs` files never enter product output.
                let compile_tmp = tempfile::Builder::new()
                    .prefix("autoforge-a2r-compile-")
                    .tempdir()?;
                let rs_path = compile_tmp.path().join(format!("{stem}.a2rmod.rs"));
                fs::write(&rs_path, &assembled.lib_rs)?;
                let dll_file = format!("{stem}.a2rmod.dll");
                let dll_path = stage.join(&dll_file);
                let out = Command::new(&rustc_bin)
                    .args([
                        "--edition",
                        "2021",
                        "--crate-name",
                        &format!("a2r_widget_{stem}"),
                        "--crate-type",
                        "cdylib",
                        "-o",
                    ])
                    .arg(&dll_path)
                    .arg(&rs_path)
                    .current_dir(compile_tmp.path())
                    .output()
                    .map_err(|e| {
                        OutputError::Gate(GateError::MissingTool(format!(
                            "spawn `{}`: {e}",
                            rustc_bin.display()
                        )))
                    })?;

                if !out.status.success() {
                    return Err(OutputError::BuildFailed {
                        backend: "a2r".into(),
                        reason: String::from_utf8_lossy(&out.stderr).into_owned(),
                    });
                }
                cleanup_non_product_side_files(stage)?;

                let dll_sha256 = sha256_hex(&fs::read(&dll_path)?);
                let entries = assembled
                    .entries
                    .iter()
                    .map(|e| A2rEntryMeta {
                        kind: e.kind.as_str().into(),
                        msg: e.msg.clone(),
                        symbol: e.symbol.clone(),
                        thunk: e.thunk.clone(),
                    })
                    .collect();
                let cells = assembled
                    .cells
                    .iter()
                    .map(|c| A2rCellMeta {
                        name: c.name.clone(),
                        spelling: c.spelling.clone(),
                        width: c.width,
                        symbol: c.symbol.clone(),
                        str_cell: c.str_cell,
                    })
                    .collect();
                let index = A2rWidgetBundleIndex {
                    stem,
                    dll_file,
                    dll_sha256,
                    entries,
                    cells,
                };
                fs::write(
                    stage.join("a2r-widget-index.json"),
                    serde_json::to_vec_pretty(&index)?,
                )?;

                Ok(OutputManifest {
                    format: "forge.output-product/1".into(),
                    project_id: pkg_manifest.project_id.clone(),
                    publisher_id: pkg_manifest.publisher_id.clone(),
                    revision_seq: pkg_manifest.revision_seq,
                    backend: OutputBackend::A2r,
                    shape,
                    abi: "a2r.mod/1".into(),
                    uses_av_fallback: false,
                    sdk_version: pkg_manifest.sdk_version.clone(),
                    runtime_precondition:
                        "Cold A2R native a2r.mod/1 cdylib (rustc compiled); zero .rs shipped, zero AutoVM."
                            .into(),
                    source_hashes: pkg_manifest.files.clone(),
                    asset_licenses: asset_licenses.clone(),
                    entry_module: rel_path.clone(),
                })
            }
            ProductShape::Topdown2d => {
                let pairs = topdown_source_pairs(&sources);
                let (_desc, discovered) = compile_and_discover_2d(&pairs)?;
                let has_atlas_hook = pairs.iter().any(|(id, src)| {
                    id == &discovered.scene_mod_id && src.contains("fn load_atlas")
                });
                let _lock = RUSTC_ENV_GUARD.lock().unwrap();
                let prev_rustc = std::env::var_os("RUSTC");
                std::env::set_var("RUSTC", &rustc_bin);

                let build_res = (|| -> Result<(), OutputError> {
                    A2rAssetModule::build_topdown(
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
                        backend: "a2r".into(),
                        reason: e,
                    })?;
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
                        A2rAssetModule::build_topdown(
                            t_pairs,
                            t_mod,
                            Some(t_node),
                            &stage.join("lantern"),
                            None,
                        )
                        .map_err(|e| OutputError::BuildFailed {
                            backend: "a2r".into(),
                            reason: e,
                        })?;
                    }
                    Ok(())
                })();

                match prev_rustc {
                    Some(v) => std::env::set_var("RUSTC", v),
                    None => std::env::remove_var("RUSTC"),
                }
                build_res?;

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

                // Strictly remove all generated `.rs` and MSVC linker side files from product dir!
                cleanup_non_product_side_files(stage)?;

                Ok(OutputManifest {
                    format: "forge.output-product/1".into(),
                    project_id: pkg_manifest.project_id.clone(),
                    publisher_id: pkg_manifest.publisher_id.clone(),
                    revision_seq: pkg_manifest.revision_seq,
                    backend: OutputBackend::A2r,
                    shape,
                    abi: "a2r.mod/1".into(),
                    uses_av_fallback: false,
                    sdk_version: pkg_manifest.sdk_version.clone(),
                    runtime_precondition:
                        "Cold A2R Topdown2D a2r.mod/1 native cdylibs + NeutralGfxHost; zero .rs shipped, zero AutoVM."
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
                let _lock = RUSTC_ENV_GUARD.lock().unwrap();
                let prev_rustc = std::env::var_os("RUSTC");
                std::env::set_var("RUSTC", &rustc_bin);

                let eye = Vec3::from_array(SCENE3D_DEFAULT_EYE);
                let vp = scene3d_default_vp(SCENE3D_DEFAULT_PIXELS, SCENE3D_DEFAULT_EYE);
                let prep_res = PreparedLightingEnv::prepare_a2r(
                    &pairs,
                    &entry,
                    &stage.join("scene3d"),
                    SCENE3D_DEFAULT_PIXELS,
                    eye,
                    vp,
                );
                match prev_rustc {
                    Some(v) => std::env::set_var("RUSTC", v),
                    None => std::env::remove_var("RUSTC"),
                }
                prep_res.map_err(|e| OutputError::BuildFailed {
                    backend: "a2r".into(),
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
                        backend: "a2r".into(),
                        reason,
                    })?,
                )?;

                // Strictly remove all generated `.rs` and MSVC linker side files from product dir!
                cleanup_non_product_side_files(stage)?;

                Ok(OutputManifest {
                    format: "forge.output-product/1".into(),
                    project_id: pkg_manifest.project_id.clone(),
                    publisher_id: pkg_manifest.publisher_id.clone(),
                    revision_seq: pkg_manifest.revision_seq,
                    backend: OutputBackend::A2r,
                    shape,
                    abi: "a2r.mod/1".into(),
                    uses_av_fallback: false,
                    sdk_version: pkg_manifest.sdk_version.clone(),
                    runtime_precondition:
                        "Cold A2R Scene3d a2r.mod/1 native cdylib + agp::render3d; zero .rs shipped, zero AutoVM."
                            .into(),
                    source_hashes: pkg_manifest.files.clone(),
                    asset_licenses: asset_licenses.clone(),
                    entry_module: crate::scene3d_runtime::DESCRIPTOR.into(),
                })
            }
        }
    })
}

pub struct A2rWidgetRunner {
    index: A2rWidgetBundleIndex,
    library: Option<Library>,
    pub manifest: OutputManifest,
}

impl A2rWidgetRunner {
    pub fn load_cold(output_root: &Path) -> Result<Self, OutputError> {
        let manifest: OutputManifest = serde_json::from_str(&fs::read_to_string(
            output_root.join("output-manifest.json"),
        )?)?;
        if manifest.backend != OutputBackend::A2r || manifest.uses_av_fallback {
            return Err(OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: "output manifest is not an A2R artifact".into(),
            });
        }
        let index: A2rWidgetBundleIndex = serde_json::from_str(&fs::read_to_string(
            output_root.join("a2r-widget-index.json"),
        )?)?;
        let dll_path = output_root.join(&index.dll_file);
        let actual_sha = sha256_hex(&fs::read(&dll_path)?);
        if actual_sha != index.dll_sha256 {
            return Err(OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: format!(
                    "DLL digest mismatch: expected {}, got {actual_sha}",
                    index.dll_sha256
                ),
            });
        }

        let library =
            unsafe { Library::new(&dll_path) }.map_err(|e| OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: format!("load `{}`: {e}", dll_path.display()),
            })?;

        let runner = Self {
            index,
            library: Some(library),
            manifest,
        };
        runner.call_init()?;
        Ok(runner)
    }

    fn call_init(&self) -> Result<(), OutputError> {
        let lib = self.library.as_ref().expect("library live");
        let init_sym = self
            .index
            .entries
            .iter()
            .find(|e| e.kind == "init")
            .map(|e| e.symbol.as_str())
            .unwrap_or("a2r.init.v1");
        let rc = unsafe {
            let func = lib
                .get::<unsafe extern "C" fn() -> i32>(init_sym.as_bytes())
                .map_err(|e| OutputError::ExecutionFailed {
                    backend: "a2r".into(),
                    reason: format!("symbol `{init_sym}`: {e}"),
                })?;
            func()
        };
        if rc != 0 {
            return Err(OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: format!("A2R init returned {rc}"),
            });
        }
        Ok(())
    }

    pub fn dispatch(&self, msg: &str) -> Result<(), OutputError> {
        let lib = self.library.as_ref().expect("library live");
        let entry = self
            .index
            .entries
            .iter()
            .find(|e| e.kind == "handler" && e.msg.as_deref() == Some(msg))
            .ok_or_else(|| OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: format!("A2R module has no handler `{msg}`"),
            })?;
        let rc = unsafe {
            let func = lib
                .get::<unsafe extern "C" fn() -> i32>(entry.symbol.as_bytes())
                .map_err(|e| OutputError::ExecutionFailed {
                    backend: "a2r".into(),
                    reason: format!("handler `{}`: {e}", entry.symbol),
                })?;
            func()
        };
        if rc != 0 {
            return Err(OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: format!("A2R handler `{msg}` returned {rc}"),
            });
        }
        Ok(())
    }

    pub fn read_i32(&self, name: &str) -> Result<i32, OutputError> {
        let lib = self.library.as_ref().expect("library live");
        let cell = self
            .index
            .cells
            .iter()
            .find(|c| c.name == name && !c.str_cell)
            .ok_or_else(|| OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: format!("A2R integer cell `{name}` not found"),
            })?;
        let val = unsafe {
            let func = lib
                .get::<unsafe extern "C" fn() -> i64>(cell.symbol.as_bytes())
                .map_err(|e| OutputError::ExecutionFailed {
                    backend: "a2r".into(),
                    reason: format!("cell `{}`: {e}", cell.symbol),
                })?;
            func()
        };
        Ok(val as i32)
    }

    pub fn read_bool(&self, name: &str) -> Result<bool, OutputError> {
        Ok(self.read_i32(name)? != 0)
    }

    pub fn read_texts(&self) -> Result<Vec<String>, OutputError> {
        let lib = self.library.as_ref().expect("library live");
        let mut out = Vec::new();
        for entry in self.index.entries.iter().filter(|e| e.kind == "text") {
            let sym = entry.thunk.as_deref().unwrap_or(&entry.symbol);
            let mut buf = vec![0u8; 512];
            let mut len = unsafe {
                let func = lib
                    .get::<unsafe extern "C" fn(*mut u8, i32) -> i32>(sym.as_bytes())
                    .map_err(|e| OutputError::ExecutionFailed {
                        backend: "a2r".into(),
                        reason: format!("text `{sym}`: {e}"),
                    })?;
                func(buf.as_mut_ptr(), buf.len() as i32)
            };
            if len < 0 && len > i32::MIN / 2 {
                let needed = (-len) as usize + 16;
                buf.resize(needed, 0);
                len = unsafe {
                    let func = lib
                        .get::<unsafe extern "C" fn(*mut u8, i32) -> i32>(sym.as_bytes())
                        .map_err(|e| OutputError::ExecutionFailed {
                            backend: "a2r".into(),
                            reason: format!("text `{sym}`: {e}"),
                        })?;
                    func(buf.as_mut_ptr(), buf.len() as i32)
                };
            }
            if len < 0 {
                return Err(OutputError::ExecutionFailed {
                    backend: "a2r".into(),
                    reason: format!("A2R text `{sym}` returned {len}"),
                });
            }
            buf.truncate(len as usize);
            out.push(String::from_utf8_lossy(&buf).into_owned());
        }
        Ok(out)
    }
}

pub struct A2rTopdownRunner {
    pub manifest: OutputManifest,
    guest: A2rAssetGuest,
    lantern_module: Option<Rc<A2rAssetModule>>,
    lantern_dir: PathBuf,
    instances: Vec<CheckedSceneInstance>,
    host_rows: Vec<HostRow>,
    delivered: Vec<usize>,
}

impl A2rTopdownRunner {
    pub fn load_cold(output_root: &Path) -> Result<Self, OutputError> {
        let manifest: OutputManifest = serde_json::from_str(&fs::read_to_string(
            output_root.join("output-manifest.json"),
        )?)?;
        if manifest.backend != OutputBackend::A2r || manifest.uses_av_fallback {
            return Err(OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: "output manifest is not A2R".into(),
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

        let scout_mod = A2rAssetModule::load_topdown(
            pairs.clone(),
            &discovered.scene_mod_id,
            &output_root.join("scout"),
        )
        .map_err(|e| OutputError::ExecutionFailed {
            backend: "a2r".into(),
            reason: e,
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
                    A2rAssetModule::load_topdown(t_pairs, t_mod, &lantern_stage).map_err(|e| {
                        OutputError::ExecutionFailed {
                            backend: "a2r".into(),
                            reason: e,
                        }
                    })?,
                )
            } else {
                None
            }
        } else {
            None
        };

        let guest = A2rAssetGuest::open_topdown(scout_mod, output_root).map_err(|e| {
            OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: e,
            }
        })?;

        Ok(Self {
            manifest,
            guest,
            lantern_module,
            lantern_dir,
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
                backend: "a2r".into(),
                reason: e.to_string(),
            })
    }

    pub fn tick(&mut self, space: i32, x: f32, y: f32, dt: f32) -> Result<[f32; 2], OutputError> {
        let mut host = NeutralGfxHost::new(self.host_rows.clone(), &self.lantern_dir);
        host.set_input(space, x, y, false);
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
            .tick_with_graphics(Box::new(proxy))
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "a2r".into(),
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
                backend: "a2r".into(),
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
        let mut g0 = A2rAssetGuest::open_topdown(Rc::clone(lantern_module), &self.lantern_dir)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: e,
            })?;
        let mut g1 = A2rAssetGuest::open_topdown(Rc::clone(lantern_module), &self.lantern_dir)
            .map_err(|e| OutputError::ExecutionFailed {
                backend: "a2r".into(),
                reason: e,
            })?;
        for &inst in &self.delivered {
            match inst {
                0 => g0
                    .dispatch_message_with_graphics("Touch", None)
                    .map_err(|e| OutputError::ExecutionFailed {
                        backend: "a2r".into(),
                        reason: e.to_string(),
                    })?,
                1 => g1
                    .dispatch_message_with_graphics("Touch", None)
                    .map_err(|e| OutputError::ExecutionFailed {
                        backend: "a2r".into(),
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

fn resolve_rustc_binary(custom: Option<&PathBuf>) -> Result<PathBuf, OutputError> {
    if let Some(p) = custom {
        if !p.is_file() {
            return Err(OutputError::Gate(GateError::MissingTool(format!(
                "rustc not found at `{}`",
                p.display()
            ))));
        }
        return Ok(p.clone());
    }
    let from_env = std::env::var_os("RUSTC")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("rustc"));
    // Probe version quickly so missing PATH rustc fails cleanly with GateError::MissingTool.
    Command::new(&from_env)
        .arg("--version")
        .output()
        .map_err(|_| {
            OutputError::Gate(GateError::MissingTool(format!(
                "rustc executable `{}` unavailable",
                from_env.display()
            )))
        })?;
    Ok(from_env)
}

fn cleanup_non_product_side_files(dir: &Path) -> Result<(), OutputError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            cleanup_non_product_side_files(&path)?;
        } else if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
            if matches!(ext, "rs" | "exp" | "lib" | "pdb") {
                let _ = fs::remove_file(&path);
            }
        }
    }
    Ok(())
}
