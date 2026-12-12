use crate::preview::RuntimeError;
use ace_av::age_gfx::{AgeGfxCall, AgeGfxFault, AgeGfxHost, AgeGfxReturn, AgeGfxSession};
use ace_av_core::contract::Value;
use ace_core::source::age_component::{ComponentScenario, ScenarioOp};
use ace_core::source::age_h0::LegacyWidgetAlias;
use ace_core::source::age_package::{
    checked_scene_instances, compile_age_package_with_scenario, AgePackageCompilation,
    AgePackageDescription, AgeRowLayer, AgeSceneValue, CheckedSceneInstance,
};
use ace_core::source::age_resources::INSTANCE_DISPATCH_SYMBOL;
use ace_core::source::packages::{fn_symbol, PackageModuleInput, PACKAGES_CAPABILITY};
use autographics_auto_driver::authoring::document::Layer;
use autographics_auto_driver::authoring::gfx_host_arms::{HostRow, NeutralGfxHost};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::rc::Rc;
use tempfile::TempDir;

const SCENE_NODE: &str = "Scout";
const TARGET_NODE: &str = "Lantern";
const TOUCH_MESSAGE: &str = "Touch";
const ROUTE_MESSAGE: &str = "RouteTouch";

struct AvShared {
    gfx: Rc<RefCell<NeutralGfxHost>>,
    instances: Vec<CheckedSceneInstance>,
    pending: Vec<(usize, String)>,
    delivered: Vec<(usize, String)>,
}

struct AvHost(Rc<RefCell<AvShared>>);

impl AgeGfxHost for AvHost {
    fn dispatch(&mut self, symbol: &str, args: &[Value]) -> Result<AgeGfxReturn, AgeGfxFault> {
        self.0.borrow_mut().gfx.borrow_mut().dispatch(symbol, args)
    }

    fn dispatch_with_ctx(
        &mut self,
        symbol: &str,
        args: &[Value],
        ctx: &AgeGfxCall<'_>,
    ) -> Result<AgeGfxReturn, AgeGfxFault> {
        if symbol != INSTANCE_DISPATCH_SYMBOL {
            return self
                .0
                .borrow_mut()
                .gfx
                .borrow_mut()
                .dispatch_with_ctx(symbol, args, ctx);
        }
        let mut sh = self.0.borrow_mut();
        let [row_id, msg_value] = args else {
            return Err(AgeGfxFault::new(
                "bad-args",
                format!("instance.dispatch expects (i32, str), got {args:?}"),
            ));
        };
        let Value::I32(row_id) = row_id else {
            return Err(AgeGfxFault::new(
                "bad-args",
                "instance.dispatch row must be i32",
            ));
        };
        let msg = dispatch_message_text(msg_value)?;
        let total = sh.gfx.borrow().rows().len();
        if *row_id < 0 || (*row_id as usize) >= total {
            return Err(AgeGfxFault::new(
                "bad-instance",
                format!("row ordinal {row_id} out of scene range 0..{total}"),
            ));
        }
        let inst = sh
            .instances
            .iter()
            .find(|i| i.row_ordinal == *row_id)
            .ok_or_else(|| {
                AgeGfxFault::new(
                    "not-an-instance",
                    format!("scene row {row_id} is not a component instance"),
                )
            })?;
        if !inst.accepted_unit_messages.iter().any(|m| m == &msg) {
            return Err(AgeGfxFault::new(
                "bad-message",
                format!(
                    "instance `{}` ({}) does not declare message `{msg}`",
                    inst.row_name, inst.target_node
                ),
            ));
        }
        sh.pending.push((*row_id as usize, msg));
        Ok(AgeGfxReturn::Scalar(Value::I32(1)))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TopdownTickResult {
    pub player_pos: [f32; 2],
    pub last_node: i32,
    pub credits: u32,
}

pub struct TopdownAvSession {
    modules: Vec<PackageModuleInput>,
    tick_compiled: AgePackageCompilation,
    route_compiled: AgePackageCompilation,
    target_idx: usize,
    tick_sym: String,
    route_sym: String,
    shared: Rc<RefCell<AvShared>>,
    session: AgeGfxSession,
    _staging_dir: TempDir,
}

impl TopdownAvSession {
    pub fn start(
        source_files: &BTreeMap<String, String>,
        asset_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<Self, RuntimeError> {
        let staging_dir = tempfile::Builder::new()
            .prefix("autoforge-topdown-")
            .tempdir()?;
        for (rel, content) in source_files {
            let dst = staging_dir.path().join(rel);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(dst, content.as_bytes())?;
        }
        for (rel, bytes) in asset_files {
            let dst = staging_dir.path().join(rel);
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(dst, bytes)?;
        }

        let modules = build_topdown_modules(source_files)?;
        let probe = compile_with_ops(&modules, vec![])?;
        let (scene_idx, target_idx) = find_components(&probe)?;
        let initial_rows = rows_from_description(&probe.description, SCENE_NODE)?;
        let instances = checked_scene_instances(&probe.description, "topdown2d::main", SCENE_NODE)
            .map_err(RuntimeError::Execution)?;

        let tick_compiled = compile_with_ops(
            &modules,
            vec![ScenarioOp::ForNode {
                node: scene_idx,
                op: Box::new(ScenarioOp::Tick { instance: 0 }),
            }],
        )?;
        let route_compiled = compile_with_ops(
            &modules,
            vec![ScenarioOp::ForNode {
                node: scene_idx,
                op: Box::new(ScenarioOp::Send {
                    instance: 0,
                    msg: ROUTE_MESSAGE.into(),
                }),
            }],
        )?;

        let tick_sym = state_def(&tick_compiled, scene_idx, 0, "last_node")?;
        let route_sym = state_def(&route_compiled, scene_idx, 0, "touches")?;
        let gfx = Rc::new(RefCell::new(NeutralGfxHost::new(
            initial_rows,
            staging_dir.path(),
        )));
        let shared = Rc::new(RefCell::new(AvShared {
            gfx,
            instances,
            pending: Vec::new(),
            delivered: Vec::new(),
        }));
        let session = AgeGfxSession::new(Box::new(AvHost(Rc::clone(&shared))));

        Ok(Self {
            modules,
            tick_compiled,
            route_compiled,
            target_idx,
            tick_sym,
            route_sym,
            shared,
            session,
            _staging_dir: staging_dir,
        })
    }

    pub fn source_input_hash(&self) -> String {
        self.tick_compiled.identity().input_hash.clone()
    }

    pub fn player_pos(&self) -> [f32; 2] {
        self.shared
            .borrow()
            .gfx
            .borrow()
            .row(1)
            .map(|r| r.world)
            .unwrap_or([0.0, 0.0])
    }

    pub fn load_atlas_bytes(&mut self) -> Result<i32, RuntimeError> {
        let sym = fn_def(&self.tick_compiled, "load_atlas");
        self.session.begin_tick();
        match self
            .session
            .run_def(&self.tick_compiled.checked, &sym)
            .map_err(RuntimeError::Execution)?
        {
            Value::I32(n) => Ok(n),
            other => Err(RuntimeError::Execution(format!(
                "load_atlas returned {other:?}"
            ))),
        }
    }

    pub fn tick(
        &mut self,
        space: i32,
        x: f32,
        y: f32,
        dt: f32,
    ) -> Result<TopdownTickResult, RuntimeError> {
        {
            let sh = self.shared.borrow();
            let mut gfx = sh.gfx.borrow_mut();
            gfx.set_input(space, x, y, false);
            gfx.set_dt(dt);
            gfx.clear_tick_observations();
        }
        self.session.begin_tick();
        let ret = self
            .session
            .run_def(&self.tick_compiled.checked, &self.tick_sym)
            .map_err(RuntimeError::Execution)?;
        self.drain()?;
        let last_node = match ret {
            Value::I32(v) => v,
            other => {
                return Err(RuntimeError::Execution(format!(
                    "tick returned unexpected value: {other:?}"
                )));
            }
        };
        Ok(TopdownTickResult {
            player_pos: self.player_pos(),
            last_node,
            credits: self.session.credits_used(),
        })
    }

    pub fn route_touch(&mut self, dt: f32) -> Result<(), RuntimeError> {
        {
            let sh = self.shared.borrow();
            let mut gfx = sh.gfx.borrow_mut();
            gfx.set_dt(dt);
            gfx.clear_tick_observations();
        }
        self.session.begin_tick();
        self.session
            .run_def(&self.route_compiled.checked, &self.route_sym)
            .map_err(RuntimeError::Execution)?;
        self.drain()
    }

    pub fn lantern_hits(&self) -> Result<[i64; 2], RuntimeError> {
        let delivered = self.shared.borrow().delivered.clone();
        let ops: Vec<ScenarioOp> = delivered
            .iter()
            .map(|(inst, msg)| ScenarioOp::ForNode {
                node: self.target_idx,
                op: Box::new(ScenarioOp::Send {
                    instance: *inst,
                    msg: msg.clone(),
                }),
            })
            .collect();
        let compiled = compile_with_ops(&self.modules, ops)?;
        let mut hits = [0i64; 2];
        for (idx, slot) in hits.iter_mut().enumerate() {
            let sym = state_def(&compiled, self.target_idx, idx, "hits")?;
            let val = ace_av::age_gfx::execute_without_host(&compiled.checked, &sym)
                .map_err(|e| RuntimeError::Execution(format!("read Lantern[{idx}].hits: {e}")))?;
            *slot = match val {
                Value::I32(n) => i64::from(n),
                Value::I64(n) => n,
                other => {
                    return Err(RuntimeError::Execution(format!(
                        "unexpected hits value: {other:?}"
                    )));
                }
            };
        }
        Ok(hits)
    }

    pub fn close(mut self) {
        self.session.stop();
    }

    fn drain(&mut self) -> Result<(), RuntimeError> {
        let mut sh = self.shared.borrow_mut();
        let pending = std::mem::take(&mut sh.pending);
        for (row, msg) in pending {
            let inst = sh
                .instances
                .iter()
                .find(|i| i.row_ordinal as usize == row)
                .cloned()
                .ok_or_else(|| {
                    RuntimeError::Execution(format!("row {row} is not a component instance"))
                })?;
            if inst.target_node != TARGET_NODE || msg != TOUCH_MESSAGE {
                return Err(RuntimeError::Execution(format!(
                    "unexpected instance dispatch ({row}, {msg:?})"
                )));
            }
            sh.delivered.push((inst.instance_index, msg));
        }
        Ok(())
    }
}

fn dispatch_message_text(value: &Value) -> Result<String, AgeGfxFault> {
    let bad = |what: &str| AgeGfxFault::new("bad-args", what);
    match value {
        Value::Str(handle) => {
            String::from_utf8(handle.bytes().to_vec()).map_err(|_| bad("non-utf8 dispatch message"))
        }
        Value::StrView(view) => {
            let bytes: &[u8] = match &view.src {
                ace_av_core::contract::StrViewSrc::Share(handle) => handle.bytes(),
                ace_av_core::contract::StrViewSrc::Static { buf } => buf,
            };
            String::from_utf8(bytes.to_vec()).map_err(|_| bad("non-utf8 dispatch message"))
        }
        other => Err(AgeGfxFault::new(
            "bad-args",
            format!("instance.dispatch msg must be str, got {other:?}"),
        )),
    }
}

fn build_topdown_modules(
    source_files: &BTreeMap<String, String>,
) -> Result<Vec<PackageModuleInput>, RuntimeError> {
    let mut entries: Vec<(String, String)> = source_files
        .iter()
        .filter(|(k, _)| k.ends_with(".at"))
        .map(|(k, v)| {
            let stem = std::path::Path::new(k)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("main")
                .to_string();
            (stem, v.clone())
        })
        .collect();
    entries.sort_by_key(|(id, _)| match id.as_str() {
        "resources" => (0, String::new()),
        "target" => (1, String::new()),
        "main" => (2, String::new()),
        other => (3, other.to_string()),
    });
    if entries.is_empty() {
        return Err(RuntimeError::Execution(
            "no .at modules found for TopdownAvSession".into(),
        ));
    }
    Ok(entries
        .into_iter()
        .map(|(id, source)| PackageModuleInput {
            package: "topdown2d".into(),
            version: "1.0.0".into(),
            id,
            source,
            provider: None,
        })
        .collect())
}

fn compile_with_ops(
    modules: &[PackageModuleInput],
    ops: Vec<ScenarioOp>,
) -> Result<AgePackageCompilation, RuntimeError> {
    compile_age_package_with_scenario(
        modules,
        "topdown2d::main",
        LegacyWidgetAlias::Reject,
        &[PACKAGES_CAPABILITY.to_string()],
        &ComponentScenario { instances: 2, ops },
    )
    .map_err(|ds| {
        let msg = ds
            .iter()
            .map(|d| format!("{}: {}", d.code, d.message))
            .collect::<Vec<_>>()
            .join("; ");
        RuntimeError::Execution(msg)
    })
}

fn find_components(compiled: &AgePackageCompilation) -> Result<(usize, usize), RuntimeError> {
    let mut scene_idx = None;
    let mut target_idx = None;
    for (idx, comp) in compiled.description.components.iter().enumerate() {
        if comp.name == SCENE_NODE {
            scene_idx = Some(idx);
        } else if comp.name == TARGET_NODE {
            target_idx = Some(idx);
        }
    }
    match (scene_idx, target_idx) {
        (Some(s), Some(t)) => Ok((s, t)),
        _ => Err(RuntimeError::Execution(format!(
            "expected `{SCENE_NODE}` and `{TARGET_NODE}` components"
        ))),
    }
}

fn state_def(
    compiled: &AgePackageCompilation,
    comp_idx: usize,
    inst: usize,
    field: &str,
) -> Result<String, RuntimeError> {
    let candidates = if comp_idx == 0 {
        vec![
            format!("__age_state_{inst}_{field}"),
            format!("__age_state_n0_{inst}_{field}"),
        ]
    } else {
        vec![
            format!("__age_state_n{comp_idx}_{inst}_{field}"),
            format!("__age_state_{inst}_{field}"),
        ]
    };
    for name in &candidates {
        if let Some(sym) = compiled.symbol_of(name) {
            return Ok(format!("d_{sym}"));
        }
    }
    Err(RuntimeError::Execution(format!(
        "no state symbol among {candidates:?}"
    )))
}

fn fn_def(compiled: &AgePackageCompilation, fn_name: &str) -> String {
    if let Some(sym) = compiled.symbol_of(fn_name) {
        return format!("d_{sym}");
    }
    let sym = fn_symbol("topdown2d", "main", fn_name, "topdown2d::main");
    format!("d_{sym}")
}

fn rows_from_description(
    description: &AgePackageDescription,
    node: &str,
) -> Result<Vec<HostRow>, RuntimeError> {
    let component = description
        .components
        .iter()
        .find(|c| c.name == node)
        .ok_or_else(|| {
            RuntimeError::Execution(format!("component `{node}` missing from description"))
        })?;
    component
        .scene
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
            let pos = floats("position").ok_or_else(|| {
                RuntimeError::Execution(format!("row {ordinal} missing position"))
            })?;
            let size = floats("size")
                .ok_or_else(|| RuntimeError::Execution(format!("row {ordinal} missing size")))?;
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
