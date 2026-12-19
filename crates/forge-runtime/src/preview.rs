use crate::language::{
    LanguagePort, ProjectProfileKind, SourceDiagnostic, VerifiedKind, VerifiedSceneShape,
    VerifiedWidgetElement,
};
use crate::selection::{HitElement, HitLayer, ViewportTransform};
use ace_av::age_component::ComponentFieldValue;
use ace_av::age_package::SceneObserved;
use ace_av::component_event_sessions::{ComponentEventSession, ComponentEventSessionProgram};
use ace_core::source::age_h0::LegacyWidgetAlias;
use age_ace_session::AgeSession;
use forge_project::{SourceKey, SourceSpan};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use thiserror::Error;

/// AV also reports states-only mode for valid button-only applications.
/// A real lowering failure has a reason and must still reach the caller.
pub(crate) fn observe_texts(
    program: &ComponentEventSessionProgram,
    session: &mut ComponentEventSession,
) -> Result<Vec<String>, RuntimeError> {
    if !program.texts_available && program.texts_unavailable_reason.is_none() {
        return Ok(Vec::new());
    }
    session.read_texts().map_err(RuntimeError::Execution)
}

static NEXT_SESSION_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreationSlotRef {
    pub owner_key: SourceKey,
    pub action: String,
    pub target_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewGrants {
    pub graphics: bool,
    pub input: bool,
    pub net: bool,
    pub file_write: bool,
}

impl PreviewGrants {
    pub fn default_minimal() -> Self {
        Self {
            graphics: true,
            input: true,
            net: false,
            file_write: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct PreviewRequest {
    pub project_id: String,
    pub revision_seq: u64,
    pub candidate_files: BTreeMap<String, String>,
    pub candidate_assets: BTreeMap<String, Vec<u8>>,
    pub grants: PreviewGrants,
    pub viewport: ViewportTransform,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub session_id: u64,
    pub revision_seq: u64,
    pub frame_seq: u64,
    pub texts: Vec<String>,
    pub states: BTreeMap<String, String>,
    pub scene_shapes: Vec<VerifiedSceneShape>,
    pub framebuffer_hash: String,
    pub source_input_hash: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnerRegistrySnapshot {
    pub active_sessions: usize,
    pub active_staging_dirs: usize,
    pub total_runs: u64,
    pub total_stops: u64,
}

#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("preview grant denied: `{0}` is not authorized for isolated preview")]
    GrantDenied(String),

    #[error("compilation failed with {} diagnostic(s)", .0.len())]
    CompileFailed(Vec<SourceDiagnostic>),

    #[error("preview session {0} is closed")]
    SessionClosed(u64),

    #[error("preview session is stopped; explicit Run required")]
    SessionStopped,

    #[error("selection rejected: {0}")]
    InvalidSelection(String),

    #[error("readonly selection `{0}`: {1}")]
    ReadOnlySelection(String, String),

    #[error("runtime execution failed: {0}")]
    Execution(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Default)]
struct RegistryInner {
    active_sessions: BTreeSet<u64>,
    active_staging_dirs: BTreeSet<PathBuf>,
    total_runs: u64,
    total_stops: u64,
}

#[derive(Clone, Default)]
pub struct OwnerRegistry {
    inner: Arc<Mutex<RegistryInner>>,
}

impl OwnerRegistry {
    pub fn snapshot(&self) -> OwnerRegistrySnapshot {
        let guard = self.inner.lock().unwrap();
        OwnerRegistrySnapshot {
            active_sessions: guard.active_sessions.len(),
            active_staging_dirs: guard.active_staging_dirs.len(),
            total_runs: guard.total_runs,
            total_stops: guard.total_stops,
        }
    }

    pub(crate) fn register_external_session(&self, id: u64) {
        let mut guard = self.inner.lock().unwrap();
        guard.active_sessions.insert(id);
        guard.total_runs += 1;
    }

    pub(crate) fn unregister_external_session(&self, id: u64) {
        let mut guard = self.inner.lock().unwrap();
        if guard.active_sessions.remove(&id) {
            guard.total_stops += 1;
        }
    }
}

enum RuntimeBackend {
    Ui {
        entry_rel_path: String,
        #[allow(dead_code)]
        source: String,
        node_name: String,
        elements: Vec<VerifiedWidgetElement>,
        view_tree: Vec<VerifiedWidgetElement>,
        program: ComponentEventSessionProgram,
        session: Option<ComponentEventSession>,
    },
    Scene2D {
        #[allow(dead_code)]
        modules: Vec<(String, String)>,
        entry_module: String,
        node_name: String,
        shapes: Vec<VerifiedSceneShape>,
        session: Option<AgeSession>,
    },
    View3d {
        #[allow(dead_code)]
        entry_module: String,
        node_name: String,
        primitive_names: Vec<String>,
        light_count: usize,
        has_camera: bool,
        gameplay_title: Option<String>,
        collectible_count: usize,
        atmosphere: Option<String>,
    },
}

pub struct PreviewSession {
    pub session_id: u64,
    pub project_id: String,
    pub revision_seq: u64,
    pub profile: ProjectProfileKind,
    pub grants: PreviewGrants,
    pub viewport: ViewportTransform,
    pub frame_seq: u64,
    pub runs: u64,
    pub stops: u64,
    pub closed: bool,
    pub stopped: bool,
    pub source_input_hash: String,
    staging_dir: Option<TempDir>,
    staging_path: PathBuf,
    registry: OwnerRegistry,
    backend: RuntimeBackend,
    last_observation: Option<Observation>,
}

impl PreviewSession {
    pub fn start(
        req: PreviewRequest,
        registry: Option<OwnerRegistry>,
    ) -> Result<Self, RuntimeError> {
        if req.grants.net {
            return Err(RuntimeError::GrantDenied("net".into()));
        }
        if req.grants.file_write {
            return Err(RuntimeError::GrantDenied("file_write".into()));
        }
        if !req.grants.graphics || !req.grants.input {
            return Err(RuntimeError::GrantDenied(
                "graphics and input grants are required".into(),
            ));
        }

        let verified = LanguagePort::verify_project(&req.candidate_files)
            .map_err(RuntimeError::CompileFailed)?;

        let staging_dir = tempfile::Builder::new()
            .prefix("autoforge-preview-")
            .tempdir()?;
        let staging_path = staging_dir.path().to_path_buf();

        for (rel, content) in &req.candidate_files {
            let target = staging_path.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(target, content.as_bytes())?;
        }
        for (rel, bytes) in &req.candidate_assets {
            let target = staging_path.join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(target, bytes)?;
        }

        let session_id = NEXT_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        let backend = match verified.kind {
            VerifiedKind::UiWidget {
                entry_rel_path,
                source,
                node_name,
                elements,
                view_tree,
            } => {
                let program = ComponentEventSessionProgram::compile(
                    &source,
                    &entry_rel_path,
                    LegacyWidgetAlias::Accept,
                )
                .map_err(RuntimeError::Execution)?;
                let session = program.open_session(&[]).map_err(RuntimeError::Execution)?;
                RuntimeBackend::Ui {
                    entry_rel_path,
                    source,
                    node_name,
                    elements,
                    view_tree,
                    program,
                    session: Some(session),
                }
            }
            VerifiedKind::Scene2D {
                modules,
                entry_module,
                node_name,
                shapes,
                ..
            } => {
                let age_session =
                    match AgeSession::open_modules(&modules, &entry_module, 1, Vec::new()) {
                        Ok(s) => Some(s),
                        Err(errs) => {
                            let joined = errs.join("; ");
                            if joined.contains("no text leaves")
                                && modules.iter().any(|(_, src)| src.contains("on Life.Tick"))
                            {
                                None
                            } else {
                                return Err(RuntimeError::Execution(joined));
                            }
                        }
                    };
                RuntimeBackend::Scene2D {
                    modules,
                    entry_module,
                    node_name,
                    shapes,
                    session: age_session,
                }
            }
            VerifiedKind::View3d {
                entry_module,
                node_name,
                observed,
                ..
            } => {
                let primitive_names = observed
                    .procedural
                    .as_ref()
                    .map(|p| p.primitives.iter().map(|pr| pr.name.clone()).collect())
                    .unwrap_or_default();
                let light_count = usize::from(observed.hemisphere.is_some())
                    + observed.directionals.len()
                    + observed.points.len()
                    + observed.spots.len();
                let has_camera = observed.camera.is_some();
                let gp_doc = req
                    .candidate_assets
                    .get(crate::DEFAULT_GAMEPLAY3D_REL)
                    .and_then(|bytes| {
                        serde_json::from_slice::<crate::ForgeGameplay3dDoc>(bytes).ok()
                    });
                let gameplay_title = gp_doc.as_ref().map(|d| d.title.clone());
                let collectible_count = gp_doc.as_ref().map(|d| d.collectibles.len()).unwrap_or(0);
                let atmosphere = gp_doc.as_ref().map(|d| d.atmosphere.label().to_string());
                RuntimeBackend::View3d {
                    entry_module,
                    node_name,
                    primitive_names,
                    light_count,
                    has_camera,
                    gameplay_title,
                    collectible_count,
                    atmosphere,
                }
            }
        };

        let reg = registry.unwrap_or_default();
        {
            let mut g = reg.inner.lock().unwrap();
            g.active_sessions.insert(session_id);
            g.active_staging_dirs.insert(staging_path.clone());
            g.total_runs += 1;
        }

        let mut this = Self {
            session_id,
            project_id: req.project_id,
            revision_seq: req.revision_seq,
            profile: verified.profile,
            grants: req.grants,
            viewport: req.viewport,
            frame_seq: 1,
            runs: 1,
            stops: 0,
            closed: false,
            stopped: false,
            source_input_hash: verified.input_hash,
            staging_dir: Some(staging_dir),
            staging_path,
            registry: reg,
            backend,
            last_observation: None,
        };
        let obs = this.observe()?;
        this.last_observation = Some(obs);
        Ok(this)
    }

    pub fn staging_dir_exists(&self) -> bool {
        self.staging_path.exists()
    }

    pub fn dispatch_event(
        &mut self,
        msg: &str,
        args: &[ComponentFieldValue],
    ) -> Result<Observation, RuntimeError> {
        if self.closed {
            return Err(RuntimeError::SessionClosed(self.session_id));
        }
        if self.stopped {
            return Err(RuntimeError::SessionStopped);
        }
        match &mut self.backend {
            RuntimeBackend::Ui { session, .. } => {
                let s = session
                    .as_mut()
                    .ok_or(RuntimeError::SessionClosed(self.session_id))?;
                s.dispatch(msg, args).map_err(RuntimeError::Execution)?;
            }
            RuntimeBackend::Scene2D { session, .. } => {
                if let Some(s) = session.as_mut() {
                    s.send(msg)
                        .map_err(|errs| RuntimeError::Execution(errs.join("; ")))?;
                }
            }
            RuntimeBackend::View3d { .. } => {}
        }
        self.frame_seq += 1;
        let obs = self.observe()?;
        self.last_observation = Some(obs.clone());
        Ok(obs)
    }

    pub fn observe(&mut self) -> Result<Observation, RuntimeError> {
        if self.closed {
            return Err(RuntimeError::SessionClosed(self.session_id));
        }
        if self.stopped {
            if let Some(obs) = &self.last_observation {
                return Ok(obs.clone());
            }
        }
        match &mut self.backend {
            RuntimeBackend::Ui {
                session,
                elements,
                program,
                ..
            } => {
                let s = session
                    .as_mut()
                    .ok_or(RuntimeError::SessionClosed(self.session_id))?;
                let texts = observe_texts(program, s)?;
                let raw_states = s.read_states().map_err(RuntimeError::Execution)?;
                let mut states = BTreeMap::new();
                for (k, v) in raw_states {
                    states.insert(k, format_field_value(&v));
                }
                let framebuffer_hash = render_ui_framebuffer_hash(&self.viewport, &texts, elements);
                Ok(Observation {
                    session_id: self.session_id,
                    revision_seq: self.revision_seq,
                    frame_seq: self.frame_seq,
                    texts,
                    states,
                    scene_shapes: vec![],
                    framebuffer_hash,
                    source_input_hash: self.source_input_hash.clone(),
                })
            }
            RuntimeBackend::Scene2D {
                modules,
                session,
                shapes,
                ..
            } => {
                let mut merged_shapes = shapes.clone();
                let mut clear_session = false;
                if let Some(s) = session.as_mut() {
                    match s.observe() {
                        Ok(observed) => {
                            if let Some(comp) = observed.components.first() {
                                for sv in &comp.scene_values {
                                    if let Some(shape) = merged_shapes
                                        .iter_mut()
                                        .find(|sh| sh.instance_name == sv.row)
                                    {
                                        match (&sv.attr[..], sv.component, &sv.value) {
                                            ("x", None, SceneObserved::F32(f)) => shape.x = *f,
                                            ("y", None, SceneObserved::F32(f)) => shape.y = *f,
                                            ("position", Some(0), SceneObserved::F32(f)) => {
                                                shape.x = *f
                                            }
                                            ("position", Some(1), SceneObserved::F32(f)) => {
                                                shape.y = *f
                                            }
                                            ("diameter", None, SceneObserved::F32(d)) => {
                                                shape.width = *d;
                                                shape.height = *d;
                                            }
                                            ("visible", None, SceneObserved::Bool(b)) => {
                                                shape.visible = *b
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                        Err(err) => {
                            if err.contains("no text leaves")
                                && modules.iter().any(|(_, src)| src.contains("on Life.Tick"))
                            {
                                clear_session = true;
                            } else {
                                return Err(RuntimeError::Execution(err));
                            }
                        }
                    }
                }
                if clear_session {
                    *session = None;
                }
                let framebuffer_hash = render_2d_framebuffer_hash(&self.viewport, &merged_shapes);
                Ok(Observation {
                    session_id: self.session_id,
                    revision_seq: self.revision_seq,
                    frame_seq: self.frame_seq,
                    texts: vec![],
                    states: BTreeMap::new(),
                    scene_shapes: merged_shapes,
                    framebuffer_hash,
                    source_input_hash: self.source_input_hash.clone(),
                })
            }
            RuntimeBackend::View3d {
                node_name,
                primitive_names,
                light_count,
                has_camera,
                gameplay_title,
                collectible_count,
                atmosphere,
                ..
            } => {
                let texts = vec![format!(
                    "View3D {} ({} primitives)",
                    node_name,
                    primitive_names.len()
                )];
                let mut states = BTreeMap::new();
                states.insert("node_name".into(), node_name.clone());
                states.insert("primitives".into(), primitive_names.len().to_string());
                states.insert("lights".into(), light_count.to_string());
                states.insert("camera".into(), if *has_camera { "1" } else { "0" }.into());
                states.insert("collectibles".into(), collectible_count.to_string());
                states.insert(
                    "atmosphere".into(),
                    atmosphere.clone().unwrap_or_else(|| "Dusk".into()),
                );
                if let Some(title) = gameplay_title {
                    states.insert("title".into(), title.clone());
                }
                Ok(Observation {
                    session_id: self.session_id,
                    revision_seq: self.revision_seq,
                    frame_seq: self.frame_seq,
                    texts,
                    states,
                    scene_shapes: vec![],
                    framebuffer_hash: self.source_input_hash.clone(),
                    source_input_hash: self.source_input_hash.clone(),
                })
            }
        }
    }

    pub fn stop(&mut self) -> Result<(), RuntimeError> {
        if self.closed {
            return Err(RuntimeError::SessionClosed(self.session_id));
        }
        if self.stopped {
            return Ok(());
        }
        self.last_observation = Some(self.observe()?);
        if let RuntimeBackend::Scene2D {
            session: Some(session),
            ..
        } = &mut self.backend
        {
            session.stop().map_err(RuntimeError::Execution)?;
        }
        self.stopped = true;
        self.stops += 1;
        {
            let mut g = self.registry.inner.lock().unwrap();
            g.total_stops += 1;
        }
        Ok(())
    }

    pub fn run(&mut self) -> Result<Observation, RuntimeError> {
        if self.closed {
            return Err(RuntimeError::SessionClosed(self.session_id));
        }
        if !self.stopped {
            return self.observe();
        }
        match &mut self.backend {
            RuntimeBackend::Ui {
                program, session, ..
            } => {
                if let Some(mut old) = session.take() {
                    old.close();
                }
                let fresh = program.open_session(&[]).map_err(RuntimeError::Execution)?;
                *session = Some(fresh);
            }
            RuntimeBackend::Scene2D {
                session: Some(session),
                ..
            } => {
                session
                    .run()
                    .map_err(|errs| RuntimeError::Execution(errs.join("; ")))?;
            }
            RuntimeBackend::Scene2D { session: None, .. } | RuntimeBackend::View3d { .. } => {}
        }
        self.stopped = false;
        self.runs += 1;
        self.frame_seq += 1;
        {
            let mut g = self.registry.inner.lock().unwrap();
            g.total_runs += 1;
        }
        let obs = self.observe()?;
        self.last_observation = Some(obs.clone());
        Ok(obs)
    }

    pub fn ui_elements(&self) -> &[VerifiedWidgetElement] {
        match &self.backend {
            RuntimeBackend::Ui { elements, .. } => elements,
            _ => &[],
        }
    }

    pub fn view_tree(&self) -> &[VerifiedWidgetElement] {
        match &self.backend {
            RuntimeBackend::Ui { view_tree, .. } => view_tree,
            _ => &[],
        }
    }

    /// Map the member reported by the rendered tree to this exact entry module.
    pub fn ui_source_key(&self, member_path: &[String]) -> Option<SourceKey> {
        let RuntimeBackend::Ui {
            entry_rel_path,
            node_name,
            ..
        } = &self.backend
        else {
            return None;
        };
        Some(SourceKey::new(
            &self.project_id,
            forge_project::source_map::module_name_from_rel_path(entry_rel_path),
            node_name,
            vec![],
            member_path.to_vec(),
        ))
    }

    pub fn hit_elements(&self) -> Vec<HitElement> {
        let mut out = Vec::new();
        match &self.backend {
            RuntimeBackend::Ui {
                entry_rel_path,
                node_name,
                elements,
                ..
            } => {
                let module = forge_project::source_map::module_name_from_rel_path(entry_rel_path);
                let mut y = 24.0_f32;
                for (idx, el) in elements.iter().enumerate() {
                    let bounds = [24.0, y, 160.0, 36.0];
                    y += 44.0;
                    out.push(HitElement {
                        kind: HitLayer::Ui,
                        bounds,
                        z_order: 100 + idx as i32,
                        visible: true,
                        source_key: Some(SourceKey::new(
                            &self.project_id,
                            &module,
                            node_name,
                            vec![],
                            el.member_path.clone(),
                        )),
                        instance_path: vec![el.label.clone().unwrap_or_else(|| el.tag.clone())],
                        readonly_reason: None,
                        action_msg: el.onclick_msg.clone(),
                        is_text_input: el.is_input,
                        creation_slot: None,
                    });
                }
            }
            RuntimeBackend::Scene2D {
                entry_module,
                node_name,
                shapes,
                ..
            } => {
                for (idx, shape) in shapes.iter().enumerate() {
                    out.push(HitElement {
                        kind: HitLayer::Scene2D,
                        bounds: [
                            shape.x - shape.width * 0.5,
                            shape.y - shape.height * 0.5,
                            shape.width,
                            shape.height,
                        ],
                        z_order: idx as i32,
                        visible: shape.visible,
                        source_key: Some(SourceKey::new(
                            &self.project_id,
                            entry_module,
                            node_name,
                            vec![shape.instance_name.clone()],
                            vec![],
                        )),
                        instance_path: vec![shape.instance_name.clone()],
                        readonly_reason: None,
                        action_msg: None,
                        is_text_input: false,
                        creation_slot: None,
                    });
                }
            }
            RuntimeBackend::View3d { .. } => {}
        }
        out
    }

    pub fn close(&mut self) {
        if self.closed {
            return;
        }
        if !self.stopped {
            let _ = self.stop();
        }
        match &mut self.backend {
            RuntimeBackend::Ui { session, .. } => {
                if let Some(mut s) = session.take() {
                    s.close();
                }
            }
            RuntimeBackend::Scene2D { .. } | RuntimeBackend::View3d { .. } => {}
        }
        self.staging_dir.take();
        self.closed = true;
        let mut g = self.registry.inner.lock().unwrap();
        g.active_sessions.remove(&self.session_id);
        g.active_staging_dirs.remove(&self.staging_path);
    }
}

impl Drop for PreviewSession {
    fn drop(&mut self) {
        self.close();
    }
}

fn format_field_value(v: &ComponentFieldValue) -> String {
    match v {
        ComponentFieldValue::Int(i) => i.to_string(),
        ComponentFieldValue::Bool(b) => b.to_string(),
        ComponentFieldValue::Str(s) => s.clone(),
        ComponentFieldValue::F32(f) => f.to_string(),
        ComponentFieldValue::F64(f) => f.to_string(),
    }
}

/// Deterministic software framebuffer digest driven strictly by real AV-observed texts and widgets.
fn render_ui_framebuffer_hash(
    viewport: &ViewportTransform,
    texts: &[String],
    elements: &[VerifiedWidgetElement],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("UI:{}x{}", viewport.width, viewport.height).as_bytes());
    for t in texts {
        hasher.update(b"\nT:");
        hasher.update(t.as_bytes());
    }
    for e in elements {
        hasher.update(b"\nE:");
        hasher.update(e.tag.as_bytes());
        hasher.update(b":");
        hasher.update(e.label.as_deref().unwrap_or("").as_bytes());
    }
    hex_hash(hasher)
}

/// Deterministic 2D scene software rasterization digest driven strictly by real AV-observed geometry & RGBA.
fn render_2d_framebuffer_hash(
    viewport: &ViewportTransform,
    shapes: &[VerifiedSceneShape],
) -> String {
    let w = (viewport.width.max(1.0) as usize).min(256);
    let h = (viewport.height.max(1.0) as usize).min(256);
    let mut buf = vec![0u8; w * h * 4];
    for shape in shapes {
        if !shape.visible {
            continue;
        }
        let r = (shape.rgba[0].clamp(0.0, 1.0) * 255.0) as u8;
        let g = (shape.rgba[1].clamp(0.0, 1.0) * 255.0) as u8;
        let b = (shape.rgba[2].clamp(0.0, 1.0) * 255.0) as u8;
        let a = (shape.rgba[3].clamp(0.0, 1.0) * 255.0) as u8;

        let cx = (w as f32 * 0.5) + (shape.x - viewport.pan_x) * viewport.zoom;
        let cy = (h as f32 * 0.5) - (shape.y - viewport.pan_y) * viewport.zoom;
        let hw = (shape.width * 0.5 * viewport.zoom).max(1.0);
        let hh = (shape.height * 0.5 * viewport.zoom).max(1.0);
        if !cx.is_finite() || !cy.is_finite() || !hw.is_finite() || !hh.is_finite() {
            continue;
        }

        let x0 = ((cx - hw).floor() as isize).clamp(0, w as isize) as usize;
        let x1 = ((cx + hw).ceil() as isize).clamp(0, w as isize) as usize;
        let y0 = ((cy - hh).floor() as isize).clamp(0, h as isize) as usize;
        let y1 = ((cy + hh).ceil() as isize).clamp(0, h as isize) as usize;
        for py in y0..y1 {
            for px in x0..x1 {
                let idx = (py * w + px) * 4;
                if let Some(pixel) = buf.get_mut(idx..idx + 4) {
                    pixel.copy_from_slice(&[r, g, b, a]);
                }
            }
        }
    }
    let mut hasher = Sha256::new();
    hasher.update(&buf);
    hex_hash(hasher)
}

fn hex_hash(hasher: Sha256) -> String {
    let bytes = hasher.finalize();
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn make_source_span(rel_path: &str, start: usize, end: usize, revision_seq: u64) -> SourceSpan {
    SourceSpan {
        rel_path: rel_path.to_string(),
        start,
        end,
        revision_seq,
    }
}
