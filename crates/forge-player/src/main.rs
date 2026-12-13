//! Standalone cold product executable (`forge-player.exe`).
//!
//! Reads `bundle-manifest.json` / `output-manifest.json` from the directory
//! containing the executable (or `--bundle-dir`), verifies digests and
//! `uses_av_fallback == false`, loads the native AC (`ac.mod/1`) or A2R
//! (`a2r.mod/1`) DLL(s), executes real product state/ticks with zero
//! AutoForge, AutoVM, or LLM involvement, and reports clean verification status.

use ace_av::age_gfx::{AgeGfxCall, AgeGfxFault, AgeGfxHost, AgeGfxReturn};
use ace_av_core::contract::Value;
use ace_core::source::age_h0::LegacyWidgetAlias;
use ace_core::source::age_package::{
    checked_scene_instances, compile_age_package, AgePackageDescription, AgeRowLayer,
    AgeSceneValue, CheckedSceneInstance,
};
use ace_core::source::packages::{PackageModuleInput, PACKAGES_CAPABILITY};
use ace_native::acmod::AcmodEntryKind;
use ace_native::acmod_load::{parse_receipt, verify as verify_ac_receipt, LoadedModule};
use autographics_auto_driver::a2r_asset::{A2rAssetGuest, A2rAssetModule};
use autographics_auto_driver::ac_asset::{AcAssetGuest, AcAssetModule};
use autographics_auto_driver::authoring::document::Layer;
use autographics_auto_driver::authoring::gfx_host_arms::{HostRow, NeutralGfxHost};
use libloading::Library;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum OutputBackend {
    Av,
    Ac,
    A2r,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ProductShape {
    WidgetApp,
    Topdown2d,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct OutputManifest {
    format: String,
    project_id: String,
    revision_seq: u64,
    backend: OutputBackend,
    shape: ProductShape,
    abi: String,
    uses_av_fallback: bool,
    sdk_version: String,
    runtime_precondition: String,
    source_hashes: BTreeMap<String, String>,
    asset_licenses: BTreeMap<String, String>,
    entry_module: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StandaloneBundleManifest {
    format: String,
    product_name: String,
    exe_file: String,
    backend: OutputBackend,
    shape: ProductShape,
    uses_av_fallback: bool,
    asset_licenses: BTreeMap<String, String>,
    output_manifest: OutputManifest,
}

#[derive(Clone, Debug, Deserialize)]
struct AcWidgetBundleIndex {
    dll_file: String,
    receipt_file: String,
    text_thunks: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct A2rEntryMeta {
    kind: String,
    msg: Option<String>,
    symbol: String,
    thunk: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct A2rCellMeta {
    symbol: String,
    str_cell: bool,
}

type RunOutcome = (Vec<String>, Vec<String>, Option<[f32; 2]>);

#[derive(Clone, Debug, Deserialize)]
struct A2rWidgetBundleIndex {
    dll_file: String,
    dll_sha256: String,
    entries: Vec<A2rEntryMeta>,
    cells: Vec<A2rCellMeta>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PlayerSmokeReport {
    format: String,
    product_name: String,
    backend: OutputBackend,
    shape: ProductShape,
    uses_av_fallback: bool,
    asset_licenses: BTreeMap<String, String>,
    texts: Vec<String>,
    events_dispatched: Vec<String>,
    tick_world: Option<[f32; 2]>,
    passed: bool,
}

#[derive(Debug, Error)]
enum PlayerError {
    #[error("argument error: {0}")]
    Arg(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("runtime error: {0}")]
    Runtime(String),
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn parse_args() -> Result<(bool, Option<PathBuf>, Option<PathBuf>), PlayerError> {
    let mut args = std::env::args().skip(1);
    let mut smoke = false;
    let mut report: Option<PathBuf> = None;
    let mut bundle_dir: Option<PathBuf> = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--smoke" => smoke = true,
            "--report" => {
                let p = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--report`".into()))?;
                report = Some(PathBuf::from(p));
            }
            "--bundle-dir" => {
                let p = args
                    .next()
                    .ok_or_else(|| PlayerError::Arg("missing value for `--bundle-dir`".into()))?;
                bundle_dir = Some(PathBuf::from(p));
            }
            other => return Err(PlayerError::Arg(format!("unknown flag `{other}`"))),
        }
    }
    Ok((smoke, report, bundle_dir))
}

fn resolve_bundle_dir(explicit: Option<PathBuf>) -> Result<PathBuf, PlayerError> {
    if let Some(dir) = explicit {
        return Ok(dir);
    }
    let exe = std::env::current_exe()?;
    let parent = exe
        .parent()
        .ok_or_else(|| PlayerError::Runtime("executable has no parent directory".into()))?;
    Ok(parent.to_path_buf())
}

fn run_bundle(bundle_dir: &Path) -> Result<PlayerSmokeReport, PlayerError> {
    let bundle_path = bundle_dir.join("bundle-manifest.json");
    let (product_name, manifest): (String, OutputManifest) = if bundle_path.is_file() {
        let bm: StandaloneBundleManifest =
            serde_json::from_str(&fs::read_to_string(&bundle_path)?)?;
        if bm.format != "forge.standalone-bundle/1" {
            return Err(PlayerError::Runtime(format!(
                "unsupported bundle format `{}`",
                bm.format
            )));
        }
        if bm.uses_av_fallback || bm.output_manifest.uses_av_fallback {
            return Err(PlayerError::Runtime(
                "refusing AV fallback inside standalone product bundle".into(),
            ));
        }
        (bm.product_name, bm.output_manifest)
    } else {
        let om: OutputManifest = serde_json::from_str(&fs::read_to_string(
            bundle_dir.join("output-manifest.json"),
        )?)?;
        if om.uses_av_fallback {
            return Err(PlayerError::Runtime(
                "refusing AV fallback inside standalone product bundle".into(),
            ));
        }
        (om.project_id.clone(), om)
    };

    if manifest.backend == OutputBackend::Av {
        return Err(PlayerError::Runtime(
            "standalone player only supports compiled AC or A2R artifacts".into(),
        ));
    }

    let (texts, events_dispatched, tick_world) = match (manifest.backend, manifest.shape) {
        (OutputBackend::Ac, ProductShape::WidgetApp) => run_ac_widget(bundle_dir)?,
        (OutputBackend::A2r, ProductShape::WidgetApp) => run_a2r_widget(bundle_dir)?,
        (OutputBackend::Ac, ProductShape::Topdown2d) => run_ac_topdown(bundle_dir, &manifest)?,
        (OutputBackend::A2r, ProductShape::Topdown2d) => run_a2r_topdown(bundle_dir, &manifest)?,
        (OutputBackend::Av, _) => unreachable!(),
    };

    Ok(PlayerSmokeReport {
        format: "forge.player-report/1".into(),
        product_name,
        backend: manifest.backend,
        shape: manifest.shape,
        uses_av_fallback: false,
        asset_licenses: manifest.asset_licenses,
        texts,
        events_dispatched,
        tick_world,
        passed: true,
    })
}

fn run_ac_widget(bundle_dir: &Path) -> Result<RunOutcome, PlayerError> {
    let index: AcWidgetBundleIndex = serde_json::from_str(&fs::read_to_string(
        bundle_dir.join("ac-widget-index.json"),
    )?)?;
    let receipt_str = fs::read_to_string(bundle_dir.join(&index.receipt_file))?;
    let receipt = parse_receipt(&receipt_str).map_err(|e| PlayerError::Runtime(e.to_string()))?;
    let state = receipt
        .state
        .as_ref()
        .filter(|_| receipt.state_mode == ace_native::acmod_load::STATE_MODE_ROOT)
        .ok_or_else(|| PlayerError::Runtime("AC widget receipt missing state-root".into()))?
        .clone();
    let dll_path = bundle_dir.join(&index.dll_file);
    let dll_bytes = fs::read(&dll_path)?;
    verify_ac_receipt(&receipt, &dll_bytes).map_err(|e| PlayerError::Runtime(e.to_string()))?;
    let module =
        LoadedModule::load(&dll_path, &receipt).map_err(|e| PlayerError::Runtime(e.to_string()))?;
    let mut root = vec![0u64; (state.size as usize).div_ceil(8)];
    let root_ptr = root.as_mut_ptr() as i64;

    let init_entry = receipt
        .entries
        .iter()
        .find(|e| e.kind == AcmodEntryKind::Init)
        .ok_or_else(|| PlayerError::Runtime("AC widget missing init entry".into()))?;
    let init_sym = module
        .symbol(&init_entry.symbol)
        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
    let init_fn: unsafe extern "C" fn(i64) -> i32 =
        unsafe { std::mem::transmute(init_sym.address()) };
    let rc = unsafe { init_fn(root_ptr) };
    if rc != 0 {
        return Err(PlayerError::Runtime(format!("AC init returned {rc}")));
    }

    let mut dispatched = Vec::new();
    if let Some(handler) = receipt
        .entries
        .iter()
        .find(|e| e.kind == AcmodEntryKind::Handler)
    {
        if let Some(msg) = &handler.message {
            let sym = module
                .symbol(&handler.symbol)
                .map_err(|e| PlayerError::Runtime(e.to_string()))?;
            let func: unsafe extern "C" fn(i64) -> i32 =
                unsafe { std::mem::transmute(sym.address()) };
            let hrc = unsafe { func(root_ptr) };
            if hrc != 0 {
                return Err(PlayerError::Runtime(format!(
                    "AC handler `{msg}` returned {hrc}"
                )));
            }
            dispatched.push(msg.clone());
        }
    }

    let mut texts = Vec::with_capacity(index.text_thunks.len());
    for thunk_sym in &index.text_thunks {
        let sym = module
            .symbol(thunk_sym)
            .map_err(|e| PlayerError::Runtime(e.to_string()))?;
        let func: unsafe extern "C" fn(i64, *mut u8, i32) -> i32 =
            unsafe { std::mem::transmute(sym.address()) };
        let mut buf = vec![0u8; 512];
        let mut len = unsafe { func(root_ptr, buf.as_mut_ptr(), buf.len() as i32) };
        if len < 0 && len > i32::MIN / 2 {
            buf.resize((-len) as usize + 16, 0);
            len = unsafe { func(root_ptr, buf.as_mut_ptr(), buf.len() as i32) };
        }
        if len < 0 {
            return Err(PlayerError::Runtime(format!(
                "AC text thunk `{thunk_sym}` failed ({len})"
            )));
        }
        buf.truncate(len as usize);
        texts.push(String::from_utf8_lossy(&buf).into_owned());
    }

    if let Ok(rel_sym) = module.symbol(&state.release_entry) {
        let release_fn: unsafe extern "C" fn(i64) -> i32 =
            unsafe { std::mem::transmute(rel_sym.address()) };
        let _ = unsafe { release_fn(root_ptr) };
    }

    Ok((texts, dispatched, None))
}

fn run_a2r_widget(bundle_dir: &Path) -> Result<RunOutcome, PlayerError> {
    let index: A2rWidgetBundleIndex = serde_json::from_str(&fs::read_to_string(
        bundle_dir.join("a2r-widget-index.json"),
    )?)?;
    let dll_path = bundle_dir.join(&index.dll_file);
    let actual_sha = sha256_hex(&fs::read(&dll_path)?);
    if actual_sha != index.dll_sha256 {
        return Err(PlayerError::Runtime(format!(
            "A2R DLL digest mismatch: expected {}, got {actual_sha}",
            index.dll_sha256
        )));
    }

    let lib = unsafe { Library::new(&dll_path) }
        .map_err(|e| PlayerError::Runtime(format!("load `{}`: {e}", dll_path.display())))?;
    let init_sym = index
        .entries
        .iter()
        .find(|e| e.kind == "init")
        .map(|e| e.symbol.as_str())
        .unwrap_or("a2r.init.v1");
    let rc = unsafe {
        let f = lib
            .get::<unsafe extern "C" fn() -> i32>(init_sym.as_bytes())
            .map_err(|e| PlayerError::Runtime(format!("init `{init_sym}`: {e}")))?;
        f()
    };
    if rc != 0 {
        return Err(PlayerError::Runtime(format!("A2R init returned {rc}")));
    }

    let mut dispatched = Vec::new();
    if let Some(handler) = index.entries.iter().find(|e| e.kind == "handler") {
        let hrc = unsafe {
            let f = lib
                .get::<unsafe extern "C" fn() -> i32>(handler.symbol.as_bytes())
                .map_err(|e| PlayerError::Runtime(format!("handler `{}`: {e}", handler.symbol)))?;
            f()
        };
        if hrc != 0 {
            return Err(PlayerError::Runtime(format!(
                "A2R handler `{}` returned {hrc}",
                handler.symbol
            )));
        }
        dispatched.push(
            handler
                .msg
                .clone()
                .unwrap_or_else(|| handler.symbol.clone()),
        );
    }

    let mut texts = Vec::new();
    for entry in index.entries.iter().filter(|e| e.kind == "text") {
        let sym = entry.thunk.as_deref().unwrap_or(&entry.symbol);
        let mut buf = vec![0u8; 512];
        let mut len = unsafe {
            let f = lib
                .get::<unsafe extern "C" fn(*mut u8, i32) -> i32>(sym.as_bytes())
                .map_err(|e| PlayerError::Runtime(format!("text `{sym}`: {e}")))?;
            f(buf.as_mut_ptr(), buf.len() as i32)
        };
        if len < 0 && len > i32::MIN / 2 {
            buf.resize((-len) as usize + 16, 0);
            len = unsafe {
                let f = lib
                    .get::<unsafe extern "C" fn(*mut u8, i32) -> i32>(sym.as_bytes())
                    .map_err(|e| PlayerError::Runtime(format!("text `{sym}`: {e}")))?;
                f(buf.as_mut_ptr(), buf.len() as i32)
            };
        }
        if len < 0 {
            return Err(PlayerError::Runtime(format!(
                "A2R text `{sym}` returned {len}"
            )));
        }
        buf.truncate(len as usize);
        texts.push(String::from_utf8_lossy(&buf).into_owned());
    }

    // Touch first scalar cell if present so cell access ABI is exercised cleanly.
    if let Some(cell) = index.cells.iter().find(|c| !c.str_cell) {
        let _ = unsafe {
            lib.get::<unsafe extern "C" fn() -> i64>(cell.symbol.as_bytes())
                .map(|f| f())
        };
    }

    Ok((texts, dispatched, None))
}

fn topdown_source_pairs(
    bundle_dir: &Path,
    manifest: &OutputManifest,
) -> Result<Vec<(String, String)>, PlayerError> {
    let mut pairs = Vec::new();
    for rel in manifest.source_hashes.keys() {
        let src = fs::read_to_string(bundle_dir.join(rel))?;
        let trimmed = rel.trim_start_matches("src/").trim_end_matches(".at");
        let mod_name = trimmed.replace('/', "::");
        pairs.push((mod_name, src));
    }
    Ok(pairs)
}

fn compile_topdown_desc(pairs: &[(String, String)]) -> Result<AgePackageDescription, PlayerError> {
    let inputs: Vec<PackageModuleInput> = pairs
        .iter()
        .map(|(id, src)| PackageModuleInput {
            package: "app".into(),
            version: "1.0.0".into(),
            id: id.clone(),
            source: src.clone(),
            provider: None,
        })
        .collect();
    let caps = [PACKAGES_CAPABILITY.to_string()];
    let compiled = compile_age_package(&inputs, "app::main", LegacyWidgetAlias::Accept, &caps)
        .map_err(|d| {
            PlayerError::Runtime(
                d.into_iter()
                    .map(|x| x.message)
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        })?;
    Ok(compiled.description)
}

fn extract_host_rows(desc: &AgePackageDescription) -> Result<Vec<HostRow>, PlayerError> {
    let comp = desc
        .components
        .iter()
        .find(|c| c.name == "Scout" && c.module == "app::main")
        .ok_or_else(|| PlayerError::Runtime("missing component `Scout` in app::main".into()))?;
    comp.scene
        .iter()
        .enumerate()
        .map(|(ordinal, row)| {
            let pos = row
                .cpu
                .iter()
                .find(|(k, _)| k == "position")
                .and_then(|(_, v)| match v {
                    AgeSceneValue::Floats(vals) if vals.len() >= 2 => Some([vals[0], vals[1]]),
                    _ => None,
                })
                .unwrap_or([0.0, 0.0]);
            let size = row
                .cpu
                .iter()
                .find(|(k, _)| k == "size")
                .and_then(|(_, v)| match v {
                    AgeSceneValue::Floats(vals) if vals.len() >= 2 => Some([vals[0], vals[1]]),
                    _ => None,
                })
                .unwrap_or([0.0, 0.0]);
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

struct SharedNeutralHost {
    inner: Arc<Mutex<NeutralGfxHost>>,
    instances: Vec<CheckedSceneInstance>,
}

impl AgeGfxHost for SharedNeutralHost {
    fn dispatch(&mut self, symbol: &str, args: &[Value]) -> Result<AgeGfxReturn, AgeGfxFault> {
        if symbol == ace_core::source::age_resources::INSTANCE_DISPATCH_SYMBOL {
            let [Value::I32(row_id), _] = args else {
                return Err(AgeGfxFault::new("bad-args", "expects (i32, str)"));
            };
            let _ = self
                .instances
                .iter()
                .find(|i| i.row_ordinal == *row_id)
                .ok_or_else(|| AgeGfxFault::new("not-an-instance", "row not instance"))?;
            return Ok(AgeGfxReturn::Scalar(Value::I32(1)));
        }
        self.inner.lock().unwrap().dispatch(symbol, args)
    }

    fn dispatch_with_ctx(
        &mut self,
        symbol: &str,
        args: &[Value],
        ctx: &AgeGfxCall<'_>,
    ) -> Result<AgeGfxReturn, AgeGfxFault> {
        if symbol == ace_core::source::age_resources::INSTANCE_DISPATCH_SYMBOL {
            return self.dispatch(symbol, args);
        }
        self.inner
            .lock()
            .unwrap()
            .dispatch_with_ctx(symbol, args, ctx)
    }
}

fn run_ac_topdown(bundle_dir: &Path, manifest: &OutputManifest) -> Result<RunOutcome, PlayerError> {
    let pairs = topdown_source_pairs(bundle_dir, manifest)?;
    let desc = compile_topdown_desc(&pairs)?;
    let mut host_rows = extract_host_rows(&desc)?;
    let instances =
        checked_scene_instances(&desc, "app::main", "Scout").map_err(PlayerError::Runtime)?;

    let scout_mod = AcAssetModule::load_topdown(pairs.clone(), "main", &bundle_dir.join("scout"))
        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
    let lantern_pairs: Vec<(String, String)> =
        pairs.into_iter().filter(|(id, _)| id == "target").collect();
    let _lantern_mod = Rc::new(
        AcAssetModule::load_topdown(lantern_pairs, "target", &bundle_dir.join("lantern"))
            .map_err(|e| PlayerError::Runtime(e.to_string()))?,
    );

    let mut guest = AcAssetGuest::open_topdown(scout_mod, bundle_dir, &desc)
        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
    let host = NeutralGfxHost::new(host_rows.clone(), bundle_dir);
    let _atlas_bytes = guest
        .run_graphics_hook_i32(Some(Box::new(host)))
        .map_err(|e| PlayerError::Runtime(e.to_string()))?;

    let mut tick_host = NeutralGfxHost::new(host_rows.clone(), bundle_dir);
    tick_host.set_input(0, 1.0, 0.0, false);
    tick_host.set_dt(0.016);
    let shared = Arc::new(Mutex::new(tick_host));
    let proxy = SharedNeutralHost {
        inner: Arc::clone(&shared),
        instances,
    };
    guest
        .tick_with_graphics(Box::new(proxy))
        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
    host_rows = shared.lock().unwrap().rows().to_vec();
    let world = host_rows.get(1).map(|r| r.world);
    Ok((
        vec!["Topdown2D AC live tick ok".into()],
        vec!["tick".into()],
        world,
    ))
}

fn run_a2r_topdown(
    bundle_dir: &Path,
    manifest: &OutputManifest,
) -> Result<RunOutcome, PlayerError> {
    let pairs = topdown_source_pairs(bundle_dir, manifest)?;
    let desc = compile_topdown_desc(&pairs)?;
    let mut host_rows = extract_host_rows(&desc)?;
    let instances =
        checked_scene_instances(&desc, "app::main", "Scout").map_err(PlayerError::Runtime)?;

    let scout_mod = A2rAssetModule::load_topdown(pairs.clone(), "main", &bundle_dir.join("scout"))
        .map_err(PlayerError::Runtime)?;
    let lantern_pairs: Vec<(String, String)> =
        pairs.into_iter().filter(|(id, _)| id == "target").collect();
    let _lantern_mod = Rc::new(
        A2rAssetModule::load_topdown(lantern_pairs, "target", &bundle_dir.join("lantern"))
            .map_err(PlayerError::Runtime)?,
    );

    let mut guest =
        A2rAssetGuest::open_topdown(scout_mod, bundle_dir).map_err(PlayerError::Runtime)?;
    let host = NeutralGfxHost::new(host_rows.clone(), bundle_dir);
    let _atlas_bytes = guest
        .run_graphics_hook_i32(Some(Box::new(host)))
        .map_err(|e| PlayerError::Runtime(e.to_string()))?;

    let mut tick_host = NeutralGfxHost::new(host_rows.clone(), bundle_dir);
    tick_host.set_input(0, 1.0, 0.0, false);
    tick_host.set_dt(0.016);
    let shared = Arc::new(Mutex::new(tick_host));
    let proxy = SharedNeutralHost {
        inner: Arc::clone(&shared),
        instances,
    };
    guest
        .tick_with_graphics(Box::new(proxy))
        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
    host_rows = shared.lock().unwrap().rows().to_vec();
    let world = host_rows.get(1).map(|r| r.world);
    Ok((
        vec!["Topdown2D A2R live tick ok".into()],
        vec!["tick".into()],
        world,
    ))
}

fn main() -> ExitCode {
    let (smoke, report_path, bundle_dir) = match parse_args() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("forge-player error: {e}");
            return ExitCode::from(2);
        }
    };

    let dir = match resolve_bundle_dir(bundle_dir) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("forge-player bundle resolution failed: {e}");
            return ExitCode::from(1);
        }
    };

    match run_bundle(&dir) {
        Ok(rep) => {
            if let Some(path) = report_path {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Err(e) = fs::write(
                    &path,
                    serde_json::to_string_pretty(&rep).unwrap_or_default(),
                ) {
                    eprintln!("forge-player failed writing report: {e}");
                    return ExitCode::from(1);
                }
            }
            if smoke {
                println!(
                    "forge-player smoke ok: product={} backend={:?} shape={:?}",
                    rep.product_name, rep.backend, rep.shape
                );
            } else {
                println!(
                    "{} running cold on {:?} ({:?})",
                    rep.product_name, rep.backend, rep.shape
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("forge-player failed: {e}");
            ExitCode::from(1)
        }
    }
}
