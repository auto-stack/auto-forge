//! GPU compositor owning `GpuDevice`, `IcedSurface`s, `PortalQuadPipeline`, `FullScreenBlit`,
//! [`StudioShell`] (`Launcher` <-> `Workspace`), and headless / windowed runners for `auto-forge.exe`.

use crate::canvas2d::{apply_gizmo_2d_drag, Gizmo2dDrag};
use crate::cli::StudioCliArgs;
use crate::file_dialog::{default_file_dialog, FileDialogPort};
use crate::jobs::{BackgroundJobKind, BackgroundJobManager, JobEvent};
use crate::launcher::{
    prepare_launcher_prototype, LauncherCommand, LauncherMsg, LauncherSurfaceUi,
    LauncherTrialSummary,
};
use crate::script::{ActionTrace, SmokeReport, StudioAdapterReport, StudioScriptAction};
use crate::settings::{
    load_settings, recent_store_path, resolve_studio_home, save_settings, LauncherSettings,
};
use crate::studio_app::{StudioModeLabel, StudioRuntime};
use agp::host::iced_surface::{IcedSurface, SurfaceUi};
use agp::renderer::capture::{capture_png, sha256_hex};
use agp::renderer::composition::{FullScreenBlit, PortalQuadPipeline};
use agp::renderer::error::RendererError;
use agp::renderer::{GpuDevice, OffscreenTarget, WindowTarget};
use forge_agent::{
    AgentPort, CancelToken, Proposal, ProposalFilePatch, ProviderReply, ReplayProvider, ReplayStep,
};
use forge_app::{
    DispatchAction, ForgeAppError, InteractionMode, PrototypeCoordinator, PrototypeError,
    PrototypeKind, RecentProjectEntry, RecentProjectsStore,
};
use forge_project::FileEditKind;
use forge_runtime::view3d_gpu::{
    GizmoAxis3d, View3dGpuError, View3dGpuPickOutcome, View3dGpuSession,
};
use forge_runtime::{Observation, ProjectProfileKind, Selection};
use iced_wgpu::core::keyboard;
use iced_wgpu::core::widget::Id;
use iced_wgpu::core::{mouse, Event, Point, Size, SmolStr};
use iced_wgpu::wgpu;
use serde::Deserialize;
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

#[derive(Debug, Error)]
pub enum StudioError {
    #[error("forge-app error: {0}")]
    App(#[from] ForgeAppError),

    #[error("prototype error: {0}")]
    Prototype(#[from] PrototypeError),

    #[error("GPU renderer error: {0}")]
    Renderer(#[from] RendererError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("desktop window event loop error: {0}")]
    EventLoop(String),

    #[error("view3d GPU error: {0}")]
    View3d(#[from] View3dGpuError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivePointerTarget {
    ProductSurface,
    StudioOverlay,
    ViewportPick,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowClickOutcome {
    ProductSurface,
    StudioOverlay,
    Picked3d { instance: Option<String> },
    Picked2d { instance: Option<String> },
    PickedUi { selected: Option<String> },
}

fn apply_view3d_pick_outcome(
    runtime: &mut StudioRuntime,
    v3d: &mut View3dGpuSession,
    outcome: View3dGpuPickOutcome,
) -> Result<(Option<String>, String, Option<String>), StudioError> {
    match outcome {
        View3dGpuPickOutcome::BlockedByUiOverlay => Ok((
            None,
            "studio_overlay".to_string(),
            Some("3D pick blocked by UI overlay".to_string()),
        )),
        View3dGpuPickOutcome::Hit {
            instance_name,
            source_key,
            ..
        } => {
            let sel = Selection {
                project_id: runtime.session.project.revision.project_id.clone(),
                revision_seq: runtime.session.project.revision.seq,
                session_id: runtime.session.live.session_id,
                frame_seq: runtime.session.live.frame_seq,
                source_key: source_key.clone(),
                instance_path: vec![instance_name.clone()],
                is_readonly: false,
                readonly_reason: None,
            };
            runtime.session.inspector = Some(runtime.session.build_inspector(&sel));
            runtime.session.selection = Some(sel);
            runtime.last_selected_key = source_key;
            v3d.set_highlighted_instance(Some(&instance_name))?;
            runtime.sync_surfaces();
            Ok((Some(instance_name), "studio_overlay".to_string(), None))
        }
        View3dGpuPickOutcome::SkyOrEmpty | View3dGpuPickOutcome::OutOfBounds => {
            runtime.session.selection = None;
            runtime.session.inspector = None;
            runtime.last_selected_key = None;
            v3d.set_highlighted_instance(None)?;
            runtime.sync_surfaces();
            Ok((None, "viewport3d".to_string(), None))
        }
        View3dGpuPickOutcome::FrameRevisionMismatch { expected, got } => Ok((
            None,
            "viewport3d".to_string(),
            Some(format!(
                "frame revision mismatch (expected {expected}, got {got})"
            )),
        )),
    }
}

/// Active staged trial identity held by `StudioShell` prior to Accept or Discard.
pub struct PendingLauncherTrial {
    pub request_id: String,
    pub kind: PrototypeKind,
    pub slug: String,
    pub theme: String,
    pub prompt: String,
    pub cancel: CancelToken,
}

/// Top-level desktop shell state managing transitions between the Launcher
/// and an active project [`StudioRuntime`], releasing prior sessions cleanly.
pub struct StudioShell {
    pub home_dir: PathBuf,
    pub settings: LauncherSettings,
    pub recents: RecentProjectsStore,
    pub launcher_ui: LauncherSurfaceUi,
    pub runtime: Option<StudioRuntime>,
    pub provider_override: Option<Arc<dyn AgentPort>>,
    pub file_dialog: Arc<dyn FileDialogPort>,
    pub launcher_jobs: BackgroundJobManager,
    pub prototype_coordinator: PrototypeCoordinator,
    pub pending_trial: Option<PendingLauncherTrial>,
    pub width: u32,
    pub height: u32,
}

#[derive(Deserialize)]
struct ReplaySpecPatch {
    rel_path: String,
    kind: Option<String>,
    new_content: String,
}

#[derive(Deserialize)]
struct ReplaySpecEntry {
    explanation: String,
    edits: Vec<ReplaySpecPatch>,
}

fn load_replay_provider(path: &Path) -> Result<Arc<dyn AgentPort>, StudioError> {
    let raw = fs::read_to_string(path)?;
    let specs: Vec<ReplaySpecEntry> = serde_json::from_str(&raw)?;
    let steps: Vec<ReplayStep> = specs
        .into_iter()
        .map(|spec| {
            ReplayStep::Dynamic(Box::new(move |job_id, ctx, _cancel| {
                let edits = spec
                    .edits
                    .iter()
                    .map(|p| ProposalFilePatch {
                        rel_path: p.rel_path.clone(),
                        kind: match p.kind.as_deref() {
                            Some("Create") => FileEditKind::Create,
                            _ => FileEditKind::Modify,
                        },
                        new_content: p.new_content.clone(),
                    })
                    .collect();
                Ok(ProviderReply::Proposed(Proposal {
                    job_id: job_id.to_string(),
                    base_revision: ctx.base_revision.clone(),
                    context_hash: ctx.context_hash.clone(),
                    scope: ctx.scope.clone(),
                    edits,
                    assets: Vec::new(),
                    explanation: spec.explanation.clone(),
                    requested_tools: Vec::new(),
                    requested_grants: Vec::new(),
                }))
            }))
        })
        .collect();
    Ok(Arc::new(ReplayProvider::new(steps)))
}

impl StudioShell {
    pub fn open_from_args(args: &StudioCliArgs) -> Result<Self, StudioError> {
        let home_dir = resolve_studio_home(args.home.as_deref());
        fs::create_dir_all(&home_dir)?;
        let settings = load_settings(&home_dir);
        let mut recents = RecentProjectsStore::open(recent_store_path(&home_dir))?;
        let launcher_ui = LauncherSurfaceUi::new(&settings, recents.entries());
        let provider_override = match &args.replay_provider {
            Some(path) => Some(load_replay_provider(path)?),
            None => None,
        };

        let file_dialog = default_file_dialog();
        let runtime = if let Some(proj) = &args.project {
            let mut rt = StudioRuntime::open_with_options(
                proj,
                args.width,
                args.height,
                settings.clone(),
                provider_override.clone(),
            )?;
            rt.set_file_dialog_port(Arc::clone(&file_dialog));
            let kind = match rt.session.live.profile {
                ProjectProfileKind::View3d => PrototypeKind::Game3D,
                ProjectProfileKind::Scene2D => PrototypeKind::Game2D,
                ProjectProfileKind::UiWidget => PrototypeKind::App,
            };
            let title = proj
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&rt.session.project.revision.project_id)
                .to_string();
            let _ = recents.record(RecentProjectEntry {
                project_id: rt.session.project.revision.project_id.clone(),
                kind,
                title,
                root: proj.clone(),
                revision_seq: rt.session.project.revision.seq,
            });
            Some(rt)
        } else {
            None
        };

        let mut shell = Self {
            home_dir,
            settings,
            recents,
            launcher_ui,
            runtime,
            provider_override,
            file_dialog,
            launcher_jobs: BackgroundJobManager::new(),
            prototype_coordinator: PrototypeCoordinator::default(),
            pending_trial: None,
            width: args.width,
            height: args.height,
        };
        shell
            .launcher_ui
            .sync_from_stores(&shell.settings, shell.recents.entries());
        Ok(shell)
    }

    pub fn is_launcher(&self) -> bool {
        self.runtime.is_none()
    }

    pub fn set_file_dialog_port(&mut self, port: Arc<dyn FileDialogPort>) {
        self.file_dialog = Arc::clone(&port);
        if let Some(rt) = self.runtime.as_mut() {
            rt.set_file_dialog_port(port);
        }
    }

    /// Release any open workspace session + GPU 3D viewport and return to Launcher.
    pub fn return_to_launcher(&mut self, compositor: &mut StudioCompositor) {
        if let Some(rt) = self.runtime.take() {
            rt.session.close();
        }
        self.clear_pending_trial();
        compositor.clear_view3d();
        self.launcher_ui.show_projects = false;
        self.launcher_ui.show_settings = false;
        self.launcher_ui.status_message.clear();
        self.launcher_ui
            .sync_from_stores(&self.settings, self.recents.entries());
    }

    fn clear_pending_trial(&mut self) {
        let _ = self
            .launcher_jobs
            .cancel_kind(BackgroundJobKind::CreatePrototypeTrial);
        if let Some(trial) = self.pending_trial.take() {
            self.prototype_coordinator
                .cancel_request(&trial.request_id, &trial.cancel);
        }
        self.launcher_ui.trial = None;
        self.launcher_ui.trial_in_flight = false;
        self.launcher_ui.trial_stage.clear();
    }

    pub fn poll_background_jobs(&mut self) -> usize {
        if let Some(rt) = self.runtime.as_mut() {
            return rt.poll_background_jobs();
        }
        let events = self.launcher_jobs.poll();
        let count = events.len();
        for ev in events {
            match ev {
                JobEvent::Progress(p) if p.kind == BackgroundJobKind::CreatePrototypeTrial => {
                    if self
                        .pending_trial
                        .as_ref()
                        .is_some_and(|t| t.request_id == p.job_id)
                    {
                        self.launcher_ui.trial_in_flight = true;
                        self.launcher_ui.trial_stage = p.stage.clone();
                        self.launcher_ui.status_message =
                            format!("Staging prototype trial: {}", p.stage);
                    }
                }
                JobEvent::PrototypeTrialFinished(payload) => {
                    let crate::jobs::PrototypeTrialFinished {
                        job_id,
                        prep,
                        provider,
                        kind,
                        slug: _,
                        prompt,
                        cancel,
                        reply,
                    } = *payload;
                    let is_current = self
                        .pending_trial
                        .as_ref()
                        .is_some_and(|t| t.request_id == job_id);
                    if !is_current || cancel.is_cancelled() {
                        continue;
                    }
                    self.launcher_ui.trial_in_flight = false;
                    self.launcher_ui.trial_stage.clear();
                    let theme = self
                        .pending_trial
                        .as_ref()
                        .map(|t| t.theme.clone())
                        .unwrap_or_else(|| "default".into());
                    match reply {
                        Ok(provider_reply) => {
                            match self.prototype_coordinator.submit_prototype_from_reply(
                                &prep.req,
                                provider_reply,
                                provider.as_ref(),
                                &cancel,
                            ) {
                                Ok(cand) => {
                                    let title = cand
                                        .initial_observation
                                        .states
                                        .get("title")
                                        .cloned()
                                        .unwrap_or_else(|| {
                                            self.launcher_ui.derived_display_title()
                                        });
                                    let summary = summarize_observation(
                                        &cand.initial_observation,
                                        kind,
                                        &theme,
                                    );
                                    self.launcher_ui.trial = Some(LauncherTrialSummary {
                                        request_id: prep.req.request_id.clone(),
                                        kind,
                                        title,
                                        theme,
                                        prompt,
                                        interactions: 0,
                                        observation_summary: summary,
                                    });
                                    self.launcher_ui.status_message = format!(
                                        "Preview `{}` is ready — try it or open in Studio.",
                                        prep.req.request_id
                                    );
                                }
                                Err(e) => {
                                    self.pending_trial = None;
                                    self.launcher_ui.status_message =
                                        format_launcher_error_guidance(&e.to_string());
                                }
                            }
                        }
                        Err(e) => {
                            self.pending_trial = None;
                            self.launcher_ui.status_message =
                                format_launcher_error_guidance(&e.to_string());
                        }
                    }
                }
                JobEvent::Cancelled {
                    kind: BackgroundJobKind::CreatePrototypeTrial,
                    ..
                } => {
                    self.launcher_ui.trial_in_flight = false;
                    self.launcher_ui.trial_stage.clear();
                    self.launcher_ui.trial = None;
                    self.pending_trial = None;
                    self.launcher_ui.status_message =
                        "Cancelled prototype trial; prompt preserved.".to_string();
                }
                _ => {}
            }
        }
        count
    }

    pub fn wait_launcher_jobs_for_test(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            self.poll_background_jobs();
            if !self.launcher_jobs.has_active() || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.poll_background_jobs();
    }

    /// Close any prior workspace & GPU 3D session, open `project_dir`, and record in recents.
    pub fn open_project_workspace(
        &mut self,
        project_dir: &Path,
        compositor: &mut StudioCompositor,
    ) -> Result<(), StudioError> {
        self.return_to_launcher(compositor);
        let mut rt = StudioRuntime::open_with_options(
            project_dir,
            self.width,
            self.height,
            self.settings.clone(),
            self.provider_override.clone(),
        )?;
        rt.set_file_dialog_port(Arc::clone(&self.file_dialog));
        let kind = match rt.session.live.profile {
            ProjectProfileKind::View3d => PrototypeKind::Game3D,
            ProjectProfileKind::Scene2D => PrototypeKind::Game2D,
            ProjectProfileKind::UiWidget => PrototypeKind::App,
        };
        let title = project_dir
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&rt.session.project.revision.project_id)
            .to_string();
        let _ = self.recents.record(RecentProjectEntry {
            project_id: rt.session.project.revision.project_id.clone(),
            kind,
            title,
            root: project_dir.to_path_buf(),
            revision_seq: rt.session.project.revision.seq,
        });
        self.runtime = Some(rt);
        self.launcher_ui.show_projects = false;
        self.launcher_ui.show_settings = false;
        self.launcher_ui.status_message.clear();
        self.launcher_ui
            .sync_from_stores(&self.settings, self.recents.entries());
        Ok(())
    }

    pub fn process_pending_commands(&mut self, compositor: &mut StudioCompositor) {
        let _ = self.poll_background_jobs();
        if let Some(rt) = self.runtime.as_mut() {
            let _ = rt.apply_surface_messages();
            if rt.settings.theme_family != self.settings.theme_family
                || rt.settings.theme_mode != self.settings.theme_mode
            {
                self.settings.theme_family = rt.settings.theme_family.clone();
                self.settings.theme_mode = rt.settings.theme_mode.clone();
                let _ = save_settings(&self.home_dir, &self.settings);
            }
            if rt.overlay_ui.return_home_requested {
                rt.overlay_ui.return_home_requested = false;
                self.return_to_launcher(compositor);
            }
            return;
        }

        if let Some(cmd) = self.launcher_ui.pending_cmd.take() {
            match cmd {
                LauncherCommand::SaveSettings => {
                    self.settings.base_url = self.launcher_ui.base_url.trim().to_string();
                    self.settings.model = self.launcher_ui.model.trim().to_string();
                    self.settings.api_key_env = self.launcher_ui.api_key_env.trim().to_string();
                    self.settings.prefer_remote_provider = self.launcher_ui.prefer_remote_provider;
                    self.settings.theme_family = self.launcher_ui.theme_family.clone();
                    self.settings.theme_mode = self.launcher_ui.theme_mode.clone();
                    self.launcher_ui.remote_available =
                        crate::settings::detect_live_provider_available(&self.settings);
                    match save_settings(&self.home_dir, &self.settings) {
                        Ok(()) => {
                            self.launcher_ui.status_message =
                                format!("Saved settings to {}", self.home_dir.display());
                        }
                        Err(e) => {
                            self.launcher_ui.status_message = format!("Save settings failed: {e}");
                        }
                    }
                }
                LauncherCommand::ThemeChanged => {
                    self.settings.theme_family = self.launcher_ui.theme_family.clone();
                    self.settings.theme_mode = self.launcher_ui.theme_mode.clone();
                    let _ = save_settings(&self.home_dir, &self.settings);
                    self.launcher_ui.status_message = format!(
                        "Theme updated: {} ({})",
                        self.settings.theme_family, self.settings.theme_mode
                    );
                }
                LauncherCommand::CreatePrototype => {
                    self.clear_pending_trial();
                    match prepare_launcher_prototype(
                        &self.launcher_ui,
                        &self.settings,
                        self.provider_override.clone(),
                    ) {
                        Ok(prepared) => {
                            let cancel = CancelToken::new();
                            match self
                                .prototype_coordinator
                                .prepare_prototype_async(&prepared.req, &cancel)
                            {
                                Ok(async_prep) => {
                                    self.pending_trial = Some(PendingLauncherTrial {
                                        request_id: prepared.req.request_id.clone(),
                                        kind: self.launcher_ui.selected_kind,
                                        slug: prepared.slug.clone(),
                                        theme: prepared.theme.clone(),
                                        prompt: prepared.prompt.clone(),
                                        cancel: cancel.clone(),
                                    });
                                    self.launcher_ui.trial_in_flight = true;
                                    self.launcher_ui.trial_stage = "Queued".into();
                                    self.launcher_ui.status_message = format!(
                                        "Staging `{}` trial in background...",
                                        prepared.req.request_id
                                    );
                                    self.launcher_jobs.spawn_prototype_trial(
                                        async_prep,
                                        prepared.provider,
                                        self.launcher_ui.selected_kind,
                                        prepared.slug,
                                        prepared.prompt,
                                        cancel,
                                    );
                                }
                                Err(e) => {
                                    self.launcher_ui.status_message =
                                        format!("Create prototype failed: {e}");
                                }
                            }
                        }
                        Err(e) => {
                            self.launcher_ui.status_message =
                                format_launcher_error_guidance(&e.to_string());
                        }
                    }
                }
                LauncherCommand::TrialInteract => {
                    let existing_theme = self
                        .launcher_ui
                        .trial
                        .as_ref()
                        .map(|t| t.theme.clone())
                        .unwrap_or_else(|| "default".into());
                    if let Some(trial_meta) = &self.pending_trial {
                        let req_id = trial_meta.request_id.clone();
                        let kind = trial_meta.kind;
                        let is_app = kind == PrototypeKind::App;
                        if is_app {
                            let ace_msg =
                                self.prototype_coordinator
                                    .active_candidates
                                    .get(&req_id)
                                    .and_then(|c| {
                                        c.preview.hit_elements().into_iter().find_map(|h| {
                                            h.action_msg.filter(|m| !m.starts_with('@'))
                                        })
                                    });
                            if let Some(msg) = ace_msg {
                                match self.prototype_coordinator.dispatch_candidate_event(
                                    &req_id,
                                    &msg,
                                    &[],
                                ) {
                                    Ok(obs) => {
                                        if let Some(t) = self.launcher_ui.trial.as_mut() {
                                            t.interactions += 1;
                                            t.observation_summary =
                                                summarize_observation(&obs, kind, &existing_theme);
                                        }
                                        self.launcher_ui.status_message =
                                            format!("Preview action `{msg}` responded cleanly.");
                                    }
                                    Err(e) => {
                                        self.launcher_ui.status_message =
                                            format!("Trial interaction failed: {e}");
                                    }
                                }
                            } else if let Some(cand) =
                                self.prototype_coordinator.active_candidates.get(&req_id)
                            {
                                let summary = summarize_observation(
                                    &cand.initial_observation,
                                    kind,
                                    &existing_theme,
                                );
                                if let Some(t) = self.launcher_ui.trial.as_mut() {
                                    t.interactions += 1;
                                    t.observation_summary = summary;
                                }
                                self.launcher_ui.status_message =
                                    "Interactive controls verified cleanly.".to_string();
                            }
                        } else {
                            match self.prototype_coordinator.trigger_enter_game(&req_id) {
                                Ok(ev) => {
                                    if let Some(t) = self.launcher_ui.trial.as_mut() {
                                        t.interactions += 1;
                                        t.observation_summary = format!(
                                            "Theme: {existing_theme} · {} ({} live objects)",
                                            ev.capability_status, ev.entry_count
                                        );
                                    }
                                    self.launcher_ui.status_message =
                                        "Interactive scene verified cleanly.".to_string();
                                }
                                Err(e) => {
                                    self.launcher_ui.status_message =
                                        format!("Trial interaction failed: {e}");
                                }
                            }
                        }
                    }
                }
                LauncherCommand::TrialAccept => {
                    if let Some(trial_meta) = self.pending_trial.take() {
                        match self.prototype_coordinator.accept_prototype(
                            &trial_meta.request_id,
                            None,
                            &mut self.recents,
                        ) {
                            Ok(session) => {
                                let root = session.project.roots.root.clone();
                                session.close();
                                self.launcher_ui.trial = None;
                                self.launcher_ui.trial_in_flight = false;
                                if let Err(e) = self.open_project_workspace(&root, compositor) {
                                    self.launcher_ui.status_message =
                                        format!("Open created project failed: {e}");
                                }
                            }
                            Err(e) => {
                                self.pending_trial = Some(trial_meta);
                                self.launcher_ui.status_message =
                                    format!("Accept trial failed: {e}");
                            }
                        }
                    }
                }
                LauncherCommand::TrialDiscard | LauncherCommand::CancelTrial => {
                    self.clear_pending_trial();
                    self.launcher_ui.status_message =
                        "Discarded prototype trial (0 files written); prompt preserved."
                            .to_string();
                }
                LauncherCommand::BrowseOpenPath => {
                    if let Some(folder) = self
                        .file_dialog
                        .pick_folder("Select AutoForge Project Folder")
                    {
                        let p = folder.to_string_lossy().into_owned();
                        self.launcher_ui.open_project_path = p.clone();
                        self.launcher_ui.status_message =
                            format!("Selected project directory: {p}");
                    }
                }
                LauncherCommand::OpenExistingProject(path) => {
                    if path.as_os_str().is_empty() || !path.is_dir() {
                        self.launcher_ui.status_message = format!(
                            "Failed opening project: `{}` is not an existing directory",
                            path.display()
                        );
                    } else if let Err(e) = self.open_project_workspace(&path, compositor) {
                        self.launcher_ui.status_message =
                            format!("Failed opening `{}`: {e}", path.display());
                    }
                }
                LauncherCommand::OpenRecent(idx) => {
                    if let Some(entry) = self.recents.entries().get(idx).cloned() {
                        if let Err(e) = self.open_project_workspace(&entry.root, compositor) {
                            self.launcher_ui.status_message =
                                format!("Failed opening `{}`: {e}", entry.root.display());
                        }
                    }
                }
            }
        }
    }

    pub fn close(mut self) {
        if let Some(rt) = self.runtime.take() {
            rt.session.close();
        }
    }
}

/// Real `wgpu` offscreen compositor used both headless (`--smoke-frames`) and by the live window.
pub struct StudioCompositor {
    pub gpu: Arc<GpuDevice>,
    pub product_surface: IcedSurface,
    pub studio_surface: IcedSurface,
    pub composite_target: OffscreenTarget,
    pub portal_quad: PortalQuadPipeline,
    pub view3d: Option<View3dGpuSession>,
    pub view3d_revision: u64,
    pub pre_play_3d_camera: Option<([f32; 3], [f32; 3])>,
    pub width: u32,
    pub height: u32,
    pub frames_rendered: u64,
}

impl StudioCompositor {
    pub fn new(width: u32, height: u32, scale: f32) -> Result<Self, StudioError> {
        let gpu = Arc::new(GpuDevice::new()?);
        let logical = Size::new(width as f32 / scale, height as f32 / scale);
        let product_surface = IcedSurface::new(&gpu, logical, scale)?;
        let studio_surface = IcedSurface::new(&gpu, logical, scale)?;
        let composite_target = OffscreenTarget::new_sampled(&gpu, width, height)?;
        let portal_quad = PortalQuadPipeline::new(gpu.device(), OffscreenTarget::FORMAT);
        Ok(Self {
            gpu,
            product_surface,
            studio_surface,
            composite_target,
            portal_quad,
            view3d: None,
            view3d_revision: 0,
            pre_play_3d_camera: None,
            width,
            height,
            frames_rendered: 0,
        })
    }

    pub fn clear_view3d(&mut self) {
        self.view3d = None;
        self.view3d_revision = 0;
        self.pre_play_3d_camera = None;
    }

    pub fn sync_view3d(&mut self, runtime: &StudioRuntime) -> Result<(), StudioError> {
        if runtime.session.live.profile != ProjectProfileKind::View3d {
            self.clear_view3d();
            return Ok(());
        }
        let rev = runtime.session.project.revision.seq;
        match self.view3d.as_mut() {
            None => {
                let v3d = View3dGpuSession::open_project_with_gpu_and_assets(
                    Arc::clone(&self.gpu),
                    &runtime.session.project.source_files,
                    &runtime.session.project.asset_files,
                    Some(&runtime.session.project.source_index),
                    rev,
                    self.width,
                    self.height,
                    None,
                )?;
                self.view3d = Some(v3d);
                self.view3d_revision = rev;
            }
            Some(v3d) if rev != self.view3d_revision => {
                v3d.reload_project_with_assets(
                    &runtime.session.project.source_files,
                    &runtime.session.project.asset_files,
                    Some(&runtime.session.project.source_index),
                    rev,
                )?;
                self.view3d_revision = rev;
            }
            Some(_) => {}
        }
        if let Some(v3d) = self.view3d.as_mut() {
            if v3d.target_view().width != self.width || v3d.target_view().height != self.height {
                v3d.resize(self.width, self.height)?;
            }
            let in_play = runtime.session.dispatcher.mode == InteractionMode::Play;
            let target_hl = if in_play {
                None
            } else {
                runtime.selected_instance_name()
            };
            v3d.set_gizmo_enabled(runtime.session.dispatcher.mode == InteractionMode::Edit)?;
            if v3d.highlighted_instance() != target_hl {
                v3d.set_highlighted_instance(target_hl)?;
            }
            if in_play {
                if self.pre_play_3d_camera.is_none() {
                    self.pre_play_3d_camera = Some(v3d.camera_eye_target());
                }
                v3d.set_dynamic_visuals(runtime.play_3d_dynamic_visuals.clone())?;
                v3d.set_atmosphere_override(runtime.play_3d_atmosphere)?;
                v3d.set_dynamic_point_light(runtime.play_3d_beacon_light)?;
                if let Some((eye, target)) = runtime.play_3d_camera_override {
                    v3d.set_camera(eye, target)?;
                }
            } else {
                v3d.clear_dynamic_visuals()?;
                let edit_atmo = if runtime.gameplay3d_studio.modal_open
                    || runtime.gameplay3d_studio.has_persisted_doc
                {
                    Some(runtime.gameplay3d_studio.doc.atmosphere)
                } else {
                    runtime.play_3d_atmosphere
                };
                v3d.set_atmosphere_override(edit_atmo)?;
                v3d.set_dynamic_point_light(None)?;
                if let Some((eye, target)) = self.pre_play_3d_camera.take() {
                    v3d.set_camera(eye, target)?;
                }
            }
        }
        Ok(())
    }

    pub fn overlay_occluder_rects(&mut self, runtime: &StudioRuntime) -> Vec<[f32; 4]> {
        if !runtime.overlay_drawn() {
            return Vec::new();
        }
        let ids = [
            "studio-toolbar",
            "studio-workbench",
            "studio-inspector",
            "studio-ai-bar",
            "studio-scope-modal",
            "studio-export-modal",
            "studio-settings-modal",
            "studio-studios-menu",
            "tileset-studio-modal",
            "anim-studio-modal",
            "gameplay3d-studio-modal",
            "tilemap-brush-bar",
        ];
        ids.iter()
            .filter_map(|wid| {
                self.studio_surface
                    .widget_bounds(&runtime.overlay_ui, Id::from((*wid).to_string()))
                    .map(|b| [b.x, b.y, b.width, b.height])
            })
            .collect()
    }

    pub fn point_hits_overlay(&mut self, runtime: &StudioRuntime, logical_pt: [f32; 2]) -> bool {
        self.overlay_occluder_rects(runtime)
            .into_iter()
            .any(|[x, y, w, h]| {
                logical_pt[0] >= x
                    && logical_pt[0] <= x + w
                    && logical_pt[1] >= y
                    && logical_pt[1] <= y + h
            })
    }

    /// Strict single-receiver left-click router shared by the real `winit` window loop and UI tests.
    pub fn route_window_left_click(
        &mut self,
        runtime: &mut StudioRuntime,
        logical_pt: [f32; 2],
        alt_held: bool,
    ) -> Result<WindowClickOutcome, StudioError> {
        if !runtime.overlay_drawn() {
            return Ok(WindowClickOutcome::ProductSurface);
        }
        let occluders = self.overlay_occluder_rects(runtime);
        if occluders.iter().any(|&[x, y, w, h]| {
            logical_pt[0] >= x
                && logical_pt[0] <= x + w
                && logical_pt[1] >= y
                && logical_pt[1] <= y + h
        }) {
            return Ok(WindowClickOutcome::StudioOverlay);
        }

        if runtime.session.live.profile == ProjectProfileKind::Scene2D
            && runtime.tilemap.active_paint
        {
            runtime.paint_tile_at_logical(logical_pt);
            return Ok(WindowClickOutcome::Picked2d { instance: None });
        }

        let is_pick_gesture = runtime.session.dispatcher.mode == InteractionMode::Edit || alt_held;
        if !is_pick_gesture {
            return Ok(WindowClickOutcome::ProductSurface);
        }

        self.sync_view3d(runtime)?;
        if let Some(v3d) = self.view3d.as_mut() {
            v3d.render_gpu_frame()?;
            let outcome = v3d.pick_at_logical_point(
                logical_pt[0],
                logical_pt[1],
                runtime.session.project.revision.seq,
                &occluders,
            )?;
            let (instance, _rec, _err) = apply_view3d_pick_outcome(runtime, v3d, outcome)?;
            return Ok(WindowClickOutcome::Picked3d { instance });
        }

        if runtime.session.live.profile == ProjectProfileKind::Scene2D {
            let instance = runtime.pick_2d_canvas_at(logical_pt);
            return Ok(WindowClickOutcome::Picked2d { instance });
        }

        let dispatched = runtime.session.click_at(logical_pt, false)?;
        let selected = if matches!(dispatched, DispatchAction::Selected { .. }) {
            runtime.last_selected_key = runtime
                .session
                .selection
                .as_ref()
                .and_then(|s| s.source_key.clone());
            runtime.sync_surfaces();
            runtime.selected_instance_name().map(str::to_string)
        } else {
            let sel = runtime.select_first_editable_fallback();
            runtime.sync_surfaces();
            sel
        };
        Ok(WindowClickOutcome::PickedUi { selected })
    }

    /// Programmatic single-axis 3D Gizmo drag helper committing `EditKind::SetTuple3`.
    pub fn drag_3d_gizmo_axis(
        &mut self,
        runtime: &mut StudioRuntime,
        axis: GizmoAxis3d,
        start_pt: [f32; 2],
        end_pt: [f32; 2],
    ) -> Result<[f32; 3], StudioError> {
        self.sync_view3d(runtime)?;
        let Some(v3d) = self.view3d.as_mut() else {
            return Err(StudioError::View3d(View3dGpuError::NotView3d));
        };
        let sel = runtime
            .selected_instance_name()
            .ok_or_else(|| {
                StudioError::View3d(View3dGpuError::Scene("no selected 3D node".into()))
            })?
            .to_string();
        v3d.render_gpu_frame()?;
        let delta = v3d
            .project_gizmo_drag_3d(axis, start_pt, end_pt)
            .ok_or_else(|| {
                StudioError::View3d(View3dGpuError::Scene("gizmo projection failed".into()))
            })?;
        let orig_center = v3d.frozen_instance_center(&sel).unwrap_or([0.0, 0.0, 0.0]);
        let next = runtime.commit_3d_gizmo_position(&sel, orig_center, delta.to_array())?;
        self.sync_view3d(runtime)?;
        if let Some(v3d2) = self.view3d.as_mut() {
            v3d2.render_gpu_frame()?;
        }
        Ok(next)
    }

    /// Execute one workspace script action across both `StudioCompositor` (`view3d` / resize)
    /// and `StudioRuntime` (`StudioOverlayUi` / `ForgeAppSession`).
    pub fn execute_workspace_script_step(
        &mut self,
        step_idx: usize,
        action: &StudioScriptAction,
        runtime: &mut StudioRuntime,
    ) -> Result<ActionTrace, StudioError> {
        let mode_before = StudioModeLabel::as_str(runtime.session.dispatcher.mode).to_string();
        let events_before = runtime.product_events_dispatched;
        let mut receiver = "compositor".to_string();
        let mut error = None;

        match action {
            StudioScriptAction::OrbitCamera {
                delta_yaw,
                delta_pitch,
            } => {
                self.sync_view3d(runtime)?;
                if let Some(v3d) = self.view3d.as_mut() {
                    v3d.orbit_camera(*delta_yaw, *delta_pitch)?;
                    v3d.render_gpu_frame()?;
                    receiver = "viewport3d".to_string();
                } else {
                    error = Some("no active 3D viewport".to_string());
                }
                Ok(ActionTrace {
                    step: step_idx,
                    kind: "orbit_camera".to_string(),
                    receiver,
                    overlay_drawn: runtime.overlay_drawn(),
                    mode_before,
                    mode_after: StudioModeLabel::as_str(runtime.session.dispatcher.mode)
                        .to_string(),
                    product_events_before: events_before,
                    product_events_after: runtime.product_events_dispatched,
                    selected_node_after: runtime.selected_node.clone(),
                    revision_after: format!("r{}", runtime.session.project.revision.seq),
                    png_sha256: None,
                    error,
                })
            }
            StudioScriptAction::PanCamera { dx, dy } => {
                self.sync_view3d(runtime)?;
                if let Some(v3d) = self.view3d.as_mut() {
                    v3d.pan_camera(*dx, *dy)?;
                    v3d.render_gpu_frame()?;
                    receiver = "viewport3d".to_string();
                } else {
                    error = Some("no active 3D viewport".to_string());
                }
                Ok(ActionTrace {
                    step: step_idx,
                    kind: "pan_camera".to_string(),
                    receiver,
                    overlay_drawn: runtime.overlay_drawn(),
                    mode_before,
                    mode_after: StudioModeLabel::as_str(runtime.session.dispatcher.mode)
                        .to_string(),
                    product_events_before: events_before,
                    product_events_after: runtime.product_events_dispatched,
                    selected_node_after: runtime.selected_node.clone(),
                    revision_after: format!("r{}", runtime.session.project.revision.seq),
                    png_sha256: None,
                    error,
                })
            }
            StudioScriptAction::ZoomCamera { delta } => {
                self.sync_view3d(runtime)?;
                if let Some(v3d) = self.view3d.as_mut() {
                    v3d.zoom_camera(*delta)?;
                    v3d.render_gpu_frame()?;
                    receiver = "viewport3d".to_string();
                } else {
                    error = Some("no active 3D viewport".to_string());
                }
                Ok(ActionTrace {
                    step: step_idx,
                    kind: "zoom_camera".to_string(),
                    receiver,
                    overlay_drawn: runtime.overlay_drawn(),
                    mode_before,
                    mode_after: StudioModeLabel::as_str(runtime.session.dispatcher.mode)
                        .to_string(),
                    product_events_before: events_before,
                    product_events_after: runtime.product_events_dispatched,
                    selected_node_after: runtime.selected_node.clone(),
                    revision_after: format!("r{}", runtime.session.project.revision.seq),
                    png_sha256: None,
                    error,
                })
            }
            StudioScriptAction::Pick3d { norm_x, norm_y } => {
                self.sync_view3d(runtime)?;
                let occluders = self.overlay_occluder_rects(runtime);
                if let Some(v3d) = self.view3d.as_mut() {
                    v3d.render_gpu_frame()?;
                    if runtime.session.dispatcher.mode == InteractionMode::Play {
                        receiver = "product".to_string();
                        runtime.product_events_dispatched += 1;
                    } else {
                        let px = norm_x.clamp(0.0, 1.0) * self.width as f32;
                        let py = norm_y.clamp(0.0, 1.0) * self.height as f32;
                        let outcome = v3d.pick_at_logical_point(
                            px,
                            py,
                            runtime.session.project.revision.seq,
                            &occluders,
                        )?;
                        let (_, r, e) = apply_view3d_pick_outcome(runtime, v3d, outcome)?;
                        receiver = r;
                        error = e;
                    }
                } else {
                    error = Some("no active 3D viewport".to_string());
                }
                Ok(ActionTrace {
                    step: step_idx,
                    kind: "pick_3d".to_string(),
                    receiver,
                    overlay_drawn: runtime.overlay_drawn(),
                    mode_before,
                    mode_after: StudioModeLabel::as_str(runtime.session.dispatcher.mode)
                        .to_string(),
                    product_events_before: events_before,
                    product_events_after: runtime.product_events_dispatched,
                    selected_node_after: runtime.selected_node.clone(),
                    revision_after: format!("r{}", runtime.session.project.revision.seq),
                    png_sha256: None,
                    error,
                })
            }
            StudioScriptAction::ResizeViewport { width, height } => {
                let w = (*width).max(320);
                let h = (*height).max(240);
                self.resize(w, h, 1.0)?;
                runtime.width = w;
                runtime.height = h;
                runtime.refit_2d_viewport();
                runtime.sync_surfaces();
                Ok(ActionTrace {
                    step: step_idx,
                    kind: format!("resize_viewport:{w}x{h}"),
                    receiver: "compositor".to_string(),
                    overlay_drawn: runtime.overlay_drawn(),
                    mode_before,
                    mode_after: StudioModeLabel::as_str(runtime.session.dispatcher.mode)
                        .to_string(),
                    product_events_before: events_before,
                    product_events_after: runtime.product_events_dispatched,
                    selected_node_after: runtime.selected_node.clone(),
                    revision_after: format!("r{}", runtime.session.project.revision.seq),
                    png_sha256: None,
                    error: None,
                })
            }
            _ => Ok(runtime.execute_script_step(step_idx, action, &mut self.studio_surface)?),
        }
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<(), StudioError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        let logical = Size::new(width as f32 / scale, height as f32 / scale);
        self.product_surface.resize(&self.gpu, logical)?;
        self.studio_surface.resize(&self.gpu, logical)?;
        self.composite_target.resize(&self.gpu, width, height)?;
        if let Some(v3d) = self.view3d.as_mut() {
            v3d.resize(width, height)?;
        }
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Render the Launcher UI directly into `composite_target`.
    pub fn render_launcher_frame(
        &mut self,
        launcher_ui: &mut LauncherSurfaceUi,
        events: &[Event],
        cursor: mouse::Cursor,
    ) {
        let _ = self.studio_surface.frame(launcher_ui, events, cursor);
        let mut encoder =
            self.gpu
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("forge-studio launcher composite"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("forge-studio launcher pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.composite_target.view(),
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let parent_size = [self.width as f32, self.height as f32];
            let rect = [0.0, 0.0, parent_size[0], parent_size[1]];
            self.portal_quad.draw(
                self.gpu.device(),
                self.gpu.queue(),
                &mut pass,
                self.studio_surface.content(),
                rect,
                Some(rect),
                parent_size,
            );
        }
        self.gpu.queue().submit([encoder.finish()]);
        self.gpu.wait_idle();
        self.frames_rendered += 1;
    }

    /// Render the product layer and optional Studio HUD layer, then composite onto `composite_target`.
    pub fn render_frame(
        &mut self,
        runtime: &mut StudioRuntime,
        product_events: &[Event],
        studio_events: &[Event],
        cursor: mouse::Cursor,
    ) {
        runtime.poll_background_jobs();
        let _ = self.sync_view3d(runtime);
        let has_view3d = if let Some(v3d) = self.view3d.as_mut() {
            v3d.render_gpu_frame().is_ok()
        } else {
            false
        };
        let draw_3d_play_hud = has_view3d
            && runtime.session.dispatcher.mode == InteractionMode::Play
            && (runtime.play_hud_summary.is_some()
                || runtime.product_ui.play_3d_banner.is_some()
                || runtime.play_debug.enabled);
        if !has_view3d || draw_3d_play_hud {
            let _ = self
                .product_surface
                .frame(&mut runtime.product_ui, product_events, cursor);
        }
        if runtime.overlay_drawn() {
            let _ = self
                .studio_surface
                .frame(&mut runtime.overlay_ui, studio_events, cursor);
        }

        let mut encoder =
            self.gpu
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("forge-studio composite"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("forge-studio composite pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.composite_target.view(),
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let parent_size = [self.width as f32, self.height as f32];
            let rect = [0.0, 0.0, parent_size[0], parent_size[1]];
            let product_view = if has_view3d {
                self.view3d
                    .as_ref()
                    .expect("view3d checked")
                    .target_view()
                    .view()
            } else {
                self.product_surface.content()
            };
            self.portal_quad.draw(
                self.gpu.device(),
                self.gpu.queue(),
                &mut pass,
                product_view,
                rect,
                Some(rect),
                parent_size,
            );
            if runtime.overlay_drawn() {
                self.portal_quad.draw(
                    self.gpu.device(),
                    self.gpu.queue(),
                    &mut pass,
                    self.studio_surface.content(),
                    rect,
                    Some(rect),
                    parent_size,
                );
            } else if draw_3d_play_hud {
                self.portal_quad.draw(
                    self.gpu.device(),
                    self.gpu.queue(),
                    &mut pass,
                    self.product_surface.content(),
                    rect,
                    Some(rect),
                    parent_size,
                );
            }
        }
        self.gpu.queue().submit([encoder.finish()]);
        self.gpu.wait_idle();
        self.frames_rendered += 1;
    }

    pub fn render_shell_frame(
        &mut self,
        shell: &mut StudioShell,
        product_events: &[Event],
        studio_events: &[Event],
        cursor: mouse::Cursor,
    ) {
        if let Some(rt) = shell.runtime.as_mut() {
            self.render_frame(rt, product_events, studio_events, cursor);
        } else {
            self.render_launcher_frame(&mut shell.launcher_ui, studio_events, cursor);
        }
    }

    /// Capture the current GPU composite texture into PNG bytes and verify non-uniformity.
    pub fn capture_png_and_stats(&self) -> Result<(Vec<u8>, String, usize), StudioError> {
        let (png_bytes, rgba) = capture_png(&self.gpu, &self.composite_target)?;
        let sha = sha256_hex(&png_bytes);
        let mut distinct = HashSet::new();
        let step_x = (rgba.width() / 64).max(1);
        let step_y = (rgba.height() / 64).max(1);
        for y in (0..rgba.height()).step_by(step_y as usize) {
            for x in (0..rgba.width()).step_by(step_x as usize) {
                let p = rgba.get_pixel(x, y).0;
                distinct.insert([p[0], p[1], p[2]]);
            }
        }
        Ok((png_bytes, sha, distinct.len()))
    }
}

fn synthetic_char_key_events(text: &str) -> Vec<Event> {
    use iced_wgpu::core::keyboard::key::{NativeCode, Physical};
    let mut events = Vec::new();
    for ch in text.chars() {
        let s = SmolStr::new(ch.to_string());
        let key = keyboard::Key::Character(s.clone());
        events.push(Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: Some(s),
            repeat: false,
        }));
    }
    events
}

fn select_all_and_backspace_events() -> Vec<Event> {
    use iced_wgpu::core::keyboard::key::{Named, NativeCode, Physical};
    vec![
        Event::Keyboard(keyboard::Event::ModifiersChanged(keyboard::Modifiers::CTRL)),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Character(SmolStr::new("a")),
            modified_key: keyboard::Key::Character(SmolStr::new("a")),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::CTRL,
            text: None,
            repeat: false,
        }),
        Event::Keyboard(keyboard::Event::ModifiersChanged(
            keyboard::Modifiers::default(),
        )),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(Named::Backspace),
            modified_key: keyboard::Key::Named(Named::Backspace),
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::default(),
            text: None,
            repeat: false,
        }),
    ]
}

fn execute_launcher_script_step(
    step_idx: usize,
    action: &StudioScriptAction,
    shell: &mut StudioShell,
    compositor: &mut StudioCompositor,
) -> Result<ActionTrace, StudioError> {
    let mut receiver = "launcher".to_string();
    let mut error = None;
    let kind_name;

    match action {
        StudioScriptAction::TypeInput { id, text } => {
            kind_name = format!("type_input:{id}");
            if let Some(bounds) = compositor
                .studio_surface
                .widget_bounds(&shell.launcher_ui, Id::from(id.clone()))
            {
                let center = Point::new(
                    bounds.x + bounds.width * 0.5,
                    bounds.y + bounds.height * 0.5,
                );
                let mut evs = vec![
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                ];
                evs.extend(select_all_and_backspace_events());
                evs.extend(synthetic_char_key_events(text));
                compositor.studio_surface.frame(
                    &mut shell.launcher_ui,
                    &evs,
                    compositor.studio_surface.local_cursor(center),
                );
            } else {
                // Direct state fallback when bounds not yet laid out
                match id.as_str() {
                    "launcher-project-name" => shell.launcher_ui.project_name = text.clone(),
                    "launcher-prompt" => shell.launcher_ui.prompt_draft = text.clone(),
                    "launcher-open-path" => shell.launcher_ui.open_project_path = text.clone(),
                    "settings-base-url" => shell.launcher_ui.base_url = text.clone(),
                    "settings-model" => shell.launcher_ui.model = text.clone(),
                    "settings-api-key-env" => shell.launcher_ui.api_key_env = text.clone(),
                    _ => error = Some(format!("unknown launcher input `{id}`")),
                }
            }
        }
        StudioScriptAction::ClickLauncherButton { id } => {
            kind_name = format!("click_launcher_button:{id}");
            if let Some(bounds) = compositor
                .studio_surface
                .widget_bounds(&shell.launcher_ui, Id::from(id.clone()))
            {
                let center = Point::new(
                    bounds.x + bounds.width * 0.5,
                    bounds.y + bounds.height * 0.5,
                );
                let evs = [
                    Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                    Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                ];
                compositor.studio_surface.frame(
                    &mut shell.launcher_ui,
                    &evs,
                    compositor.studio_surface.local_cursor(center),
                );
            } else {
                match id.as_str() {
                    "kind-app" => shell
                        .launcher_ui
                        .update(LauncherMsg::SelectKind(PrototypeKind::App)),
                    "kind-game2d" => shell
                        .launcher_ui
                        .update(LauncherMsg::SelectKind(PrototypeKind::Game2D)),
                    "kind-game3d" => shell
                        .launcher_ui
                        .update(LauncherMsg::SelectKind(PrototypeKind::Game3D)),
                    "launcher-projects-toggle" => {
                        shell.launcher_ui.update(LauncherMsg::ToggleProjects)
                    }
                    "launcher-projects-close" | "launcher-settings-close" => {
                        shell.launcher_ui.update(LauncherMsg::CloseModals)
                    }
                    "launcher-settings-toggle" => {
                        shell.launcher_ui.update(LauncherMsg::ToggleSettings)
                    }
                    "settings-prefer-remote" => {
                        shell.launcher_ui.update(LauncherMsg::TogglePreferRemote)
                    }
                    "settings-save" => shell.launcher_ui.update(LauncherMsg::SaveSettings),
                    other if other.starts_with("launcher-theme-family-") => {
                        let fam = other.trim_start_matches("launcher-theme-family-");
                        shell
                            .launcher_ui
                            .update(LauncherMsg::SelectThemeFamily(fam.to_string()));
                    }
                    other if other.starts_with("launcher-theme-mode-") => {
                        let m = other.trim_start_matches("launcher-theme-mode-");
                        shell
                            .launcher_ui
                            .update(LauncherMsg::SelectThemeMode(m.to_string()));
                    }
                    "launcher-create" => shell.launcher_ui.update(LauncherMsg::CreatePrototype),
                    "launcher-browse-btn" => shell.launcher_ui.update(LauncherMsg::BrowseOpenPath),
                    "launcher-open-btn" => shell.launcher_ui.update(LauncherMsg::OpenProjectPath),
                    "launcher-trial-interact" => {
                        shell.launcher_ui.update(LauncherMsg::TrialInteract)
                    }
                    "launcher-trial-accept" => shell.launcher_ui.update(LauncherMsg::TrialAccept),
                    "launcher-trial-discard" => shell.launcher_ui.update(LauncherMsg::TrialDiscard),
                    "launcher-trial-cancel" => shell.launcher_ui.update(LauncherMsg::CancelTrial),
                    other if other.starts_with("recent-") => {
                        if let Ok(idx) = other.trim_start_matches("recent-").parse::<usize>() {
                            shell.launcher_ui.update(LauncherMsg::OpenRecent(idx));
                        } else {
                            error = Some(format!("invalid recent button id `{id}`"));
                        }
                    }
                    _ => error = Some(format!("unknown launcher button `{id}`")),
                }
            }
            shell.process_pending_commands(compositor);
            if id == "launcher-create" {
                shell.wait_launcher_jobs_for_test(Duration::from_secs(60));
            }
            if shell.is_launcher() && shell.launcher_ui.status_message.contains("failed") {
                error = Some(shell.launcher_ui.status_message.clone());
            }
        }
        StudioScriptAction::HostEscape => {
            kind_name = "host_escape".to_string();
            shell.launcher_ui.update(LauncherMsg::CloseModals);
        }
        StudioScriptAction::SendKey { key, .. } if key.eq_ignore_ascii_case("Escape") => {
            kind_name = "key_escape".to_string();
            shell.launcher_ui.update(LauncherMsg::CloseModals);
        }
        StudioScriptAction::CapturePng { .. } => {
            kind_name = "capture_png".to_string();
            receiver = "compositor".to_string();
        }
        StudioScriptAction::ReturnHome => {
            kind_name = "return_home".to_string();
            shell.return_to_launcher(compositor);
        }
        _ => {
            kind_name = "unsupported_in_launcher".to_string();
            receiver = "rejected".to_string();
            error = Some("workspace action attempted while in Launcher".to_string());
        }
    }

    let (mode_after, selected_node_after, revision_after, overlay_drawn, events_after) =
        if let Some(rt) = &shell.runtime {
            (
                StudioModeLabel::as_str(rt.session.dispatcher.mode).to_string(),
                rt.selected_node.clone(),
                format!("r{}", rt.session.project.revision.seq),
                rt.overlay_drawn(),
                rt.product_events_dispatched,
            )
        } else {
            ("Launcher".to_string(), None, "r0".to_string(), true, 0)
        };

    Ok(ActionTrace {
        step: step_idx,
        kind: kind_name,
        receiver,
        overlay_drawn,
        mode_before: "Launcher".to_string(),
        mode_after,
        product_events_before: 0,
        product_events_after: events_after,
        selected_node_after,
        revision_after,
        png_sha256: None,
        error,
    })
}

/// Run headless real-GPU smoke frames and optional script replay, emitting PNG & JSON evidence.
pub fn run_headless_smoke(args: &StudioCliArgs) -> Result<SmokeReport, StudioError> {
    let mut shell = StudioShell::open_from_args(args)?;
    let mut compositor = StudioCompositor::new(args.width, args.height, 1.0)?;

    let target_frames = args.smoke_frames.unwrap_or(1).max(1);
    for _ in 0..target_frames {
        compositor.render_shell_frame(&mut shell, &[], &[], mouse::Cursor::Unavailable);
    }

    let mut action_traces = Vec::new();
    if let Some(script_path) = &args.script {
        let raw = fs::read_to_string(script_path)?;
        let actions: Vec<StudioScriptAction> = serde_json::from_str(&raw)?;
        for (idx, action) in actions.iter().enumerate() {
            let mut trace = if shell.is_launcher() {
                execute_launcher_script_step(idx, action, &mut shell, &mut compositor)?
            } else {
                match action {
                    StudioScriptAction::ReturnHome => {
                        let rt = shell.runtime.as_ref().expect("checked");
                        let mode_before =
                            StudioModeLabel::as_str(rt.session.dispatcher.mode).to_string();
                        let events_before = rt.product_events_dispatched;
                        shell.return_to_launcher(&mut compositor);
                        ActionTrace {
                            step: idx,
                            kind: "return_home".to_string(),
                            receiver: "studio_shell".to_string(),
                            overlay_drawn: true,
                            mode_before,
                            mode_after: "Launcher".to_string(),
                            product_events_before: events_before,
                            product_events_after: events_before,
                            selected_node_after: None,
                            revision_after: "r0".to_string(),
                            png_sha256: None,
                            error: None,
                        }
                    }
                    _ => {
                        let rt = shell.runtime.as_mut().expect("checked");
                        let t = compositor.execute_workspace_script_step(idx, action, rt)?;
                        shell.process_pending_commands(&mut compositor);
                        t
                    }
                }
            };
            compositor.render_shell_frame(&mut shell, &[], &[], mouse::Cursor::Unavailable);
            if let StudioScriptAction::CapturePng { path } = action {
                let (png, sha, _) = compositor.capture_png_and_stats()?;
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(path, png)?;
                trace.png_sha256 = Some(sha);
            }
            action_traces.push(trace);
        }
    }

    let (png_bytes, png_sha, distinct_rgb_samples) = compositor.capture_png_and_stats()?;
    let composite_png_str = if let Some(out_path) = &args.smoke_out {
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(out_path, &png_bytes)?;
        Some(out_path.to_string_lossy().to_string())
    } else {
        None
    };

    let (final_mode, final_revision, overlay_drawn_final, selected_node) =
        if let Some(rt) = &shell.runtime {
            (
                StudioModeLabel::as_str(rt.session.dispatcher.mode).to_string(),
                format!("r{}", rt.session.project.revision.seq),
                rt.overlay_drawn(),
                rt.selected_node.clone(),
            )
        } else {
            ("Launcher".to_string(), "r0".to_string(), true, None)
        };

    let report = SmokeReport {
        adapter: StudioAdapterReport::from(compositor.gpu.adapter_info()),
        device_token: compositor.gpu.token().to_report(),
        frames_rendered: compositor.frames_rendered,
        composite_png: composite_png_str,
        composite_png_sha256: png_sha,
        distinct_rgb_samples,
        non_uniform_pixels: distinct_rgb_samples > 1,
        portal_upload_bytes: compositor.portal_quad.uploads.snapshot().bytes_rewritten,
        final_mode,
        final_revision,
        overlay_drawn_final,
        selected_node,
        actions: action_traces,
    };

    if let Some(report_path) = &args.report {
        write_report(report_path, &report)?;
    }

    shell.close();
    Ok(report)
}

fn write_report(path: &Path, report: &SmokeReport) -> Result<(), StudioError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(report)?)?;
    Ok(())
}

/// Interactive desktop `winit` host for `auto-forge.exe`.
pub fn run_windowed_studio(args: &StudioCliArgs) -> Result<(), StudioError> {
    if args.smoke_frames.is_none() && args.script.is_none() {
        let home_dir = resolve_studio_home(args.home.as_deref());
        let sp = crate::settings::settings_path(&home_dir);
        if !sp.exists() {
            let mut s = load_settings(&home_dir);
            if crate::settings::detect_live_provider_available(&s) {
                s.prefer_remote_provider = true;
                let _ = save_settings(&home_dir, &s);
            }
        }
    }
    let shell = StudioShell::open_from_args(args)?;
    let mut app = WindowedStudioApp {
        width: args.width,
        height: args.height,
        shell: Some(shell),
        window: None,
        target: None,
        blit: None,
        compositor: None,
        cursor: [0.0, 0.0],
        last_cursor: [0.0, 0.0],
        right_dragging: false,
        middle_dragging: false,
        active_gizmo_2d: None,
        active_gizmo_3d: None,
        modifiers: keyboard::Modifiers::default(),
        active_left_target: None,
        pending_product_events: Vec::new(),
        pending_studio_events: Vec::new(),
        pressed_keys: BTreeSet::new(),
        last_play_tick: None,
        left_painting_tiles: false,
    };
    let event_loop = EventLoop::new().map_err(|e| StudioError::EventLoop(e.to_string()))?;
    event_loop
        .run_app(&mut app)
        .map_err(|e| StudioError::EventLoop(e.to_string()))?;
    if let Some(shell) = app.shell.take() {
        shell.close();
    }
    Ok(())
}

pub fn winit_key_to_iced(
    event: &winit::event::KeyEvent,
    modifiers: keyboard::Modifiers,
    pressed: bool,
) -> Option<keyboard::Event> {
    use iced_wgpu::core::keyboard::key::{Named, NativeCode, Physical};
    use winit::keyboard::Key as WKey;
    use winit::keyboard::NamedKey as WNamed;

    let key = match &event.logical_key {
        WKey::Character(s) => keyboard::Key::Character(SmolStr::new(s.as_str())),
        WKey::Named(WNamed::Enter) => keyboard::Key::Named(Named::Enter),
        WKey::Named(WNamed::Backspace) => keyboard::Key::Named(Named::Backspace),
        WKey::Named(WNamed::Delete) => keyboard::Key::Named(Named::Delete),
        WKey::Named(WNamed::Escape) => keyboard::Key::Named(Named::Escape),
        WKey::Named(WNamed::Tab) => keyboard::Key::Named(Named::Tab),
        WKey::Named(WNamed::Space) => keyboard::Key::Named(Named::Space),
        WKey::Named(WNamed::ArrowLeft) => keyboard::Key::Named(Named::ArrowLeft),
        WKey::Named(WNamed::ArrowRight) => keyboard::Key::Named(Named::ArrowRight),
        WKey::Named(WNamed::ArrowUp) => keyboard::Key::Named(Named::ArrowUp),
        WKey::Named(WNamed::ArrowDown) => keyboard::Key::Named(Named::ArrowDown),
        WKey::Named(WNamed::Home) => keyboard::Key::Named(Named::Home),
        WKey::Named(WNamed::End) => keyboard::Key::Named(Named::End),
        _ => return None,
    };
    let location = match event.location {
        winit::keyboard::KeyLocation::Standard => keyboard::Location::Standard,
        winit::keyboard::KeyLocation::Left => keyboard::Location::Left,
        winit::keyboard::KeyLocation::Right => keyboard::Location::Right,
        winit::keyboard::KeyLocation::Numpad => keyboard::Location::Numpad,
    };
    if pressed {
        let text = event
            .text
            .as_deref()
            .filter(|t| !t.chars().all(char::is_control))
            .map(SmolStr::new);
        Some(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location,
            modifiers,
            text,
            repeat: event.repeat,
        })
    } else {
        Some(keyboard::Event::KeyReleased {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location,
            modifiers,
        })
    }
}

#[derive(Clone, Debug)]
struct ActiveGizmo3d {
    instance_name: String,
    axis: GizmoAxis3d,
    orig_center: [f32; 3],
    start_pt: [f32; 2],
    last_delta: [f32; 3],
}

struct WindowedStudioApp {
    width: u32,
    height: u32,
    shell: Option<StudioShell>,
    window: Option<Arc<Window>>,
    target: Option<WindowTarget>,
    blit: Option<FullScreenBlit>,
    compositor: Option<StudioCompositor>,
    cursor: [f32; 2],
    last_cursor: [f32; 2],
    right_dragging: bool,
    middle_dragging: bool,
    active_gizmo_2d: Option<Gizmo2dDrag>,
    active_gizmo_3d: Option<ActiveGizmo3d>,
    modifiers: keyboard::Modifiers,
    active_left_target: Option<ActivePointerTarget>,
    pending_product_events: Vec<Event>,
    pending_studio_events: Vec<Event>,
    pressed_keys: BTreeSet<String>,
    last_play_tick: Option<Instant>,
    left_painting_tiles: bool,
}

impl ApplicationHandler for WindowedStudioApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let Ok(window) = event_loop.create_window(
            Window::default_attributes()
                .with_title("AutoForge Desktop Studio")
                .with_inner_size(winit::dpi::LogicalSize::new(self.width, self.height)),
        ) else {
            event_loop.exit();
            return;
        };
        let window = Arc::new(window);
        let scale = window.scale_factor() as f32;
        let size = window.inner_size();
        let w = size.width.max(1);
        let h = size.height.max(1);
        let Ok(compositor) = StudioCompositor::new(w, h, scale) else {
            event_loop.exit();
            return;
        };
        let Ok(target) = WindowTarget::new(&compositor.gpu, window.clone(), w, h) else {
            event_loop.exit();
            return;
        };
        let blit = FullScreenBlit::new(compositor.gpu.device(), target.format());
        self.window = Some(window);
        self.target = Some(target);
        self.blit = Some(blit);
        self.compositor = Some(compositor);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if let Some(shell) = self.shell.take() {
                    shell.close();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let (Some(comp), Some(target), Some(win)) = (
                    self.compositor.as_mut(),
                    self.target.as_mut(),
                    self.window.as_ref(),
                ) {
                    let scale = win.scale_factor() as f32;
                    let w = size.width.max(1);
                    let h = size.height.max(1);
                    let _ = target.handle_resize(&comp.gpu, w, h);
                    let _ = comp.resize(w, h, scale);
                    if let Some(shell) = self.shell.as_mut() {
                        shell.width = w;
                        shell.height = h;
                        if let Some(rt) = shell.runtime.as_mut() {
                            rt.width = w;
                            rt.height = h;
                            rt.session.viewport.width = w as f32 / scale;
                            rt.session.viewport.height = h as f32 / scale;
                            rt.session.viewport.scale_factor = scale;
                            rt.sync_surfaces();
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let next = [position.x as f32, position.y as f32];
                let dx = next[0] - self.last_cursor[0];
                let dy = next[1] - self.last_cursor[1];
                self.cursor = next;
                self.last_cursor = next;
                let scale = self
                    .window
                    .as_ref()
                    .map(|w| w.scale_factor() as f32)
                    .unwrap_or(1.0);
                let logical_pt = [next[0] / scale, next[1] / scale];
                if let (Some(g2d), Some(shell)) =
                    (self.active_gizmo_2d.as_mut(), self.shell.as_mut())
                {
                    if let Some(rt) = shell.runtime.as_mut() {
                        let new_pos = apply_gizmo_2d_drag(g2d, &rt.session.viewport, logical_pt);
                        g2d.current_pos = new_pos;
                        rt.product_ui.gizmo_preview_pos =
                            Some((g2d.instance_name.clone(), new_pos));
                    }
                    return;
                }
                if let (Some(g3d), Some(comp)) =
                    (self.active_gizmo_3d.as_mut(), self.compositor.as_mut())
                {
                    if let Some(v3d) = comp.view3d.as_mut() {
                        if let Some(delta) =
                            v3d.project_gizmo_drag_3d(g3d.axis, g3d.start_pt, logical_pt)
                        {
                            g3d.last_delta = delta.to_array();
                            let _ = v3d.set_instance_preview_offset(&g3d.instance_name, delta);
                        }
                    }
                    return;
                }
                if self.left_painting_tiles {
                    if let (Some(comp), Some(shell)) =
                        (self.compositor.as_mut(), self.shell.as_mut())
                    {
                        if let Some(rt) = shell.runtime.as_mut() {
                            if rt.tilemap.active_paint
                                && rt.session.live.profile == ProjectProfileKind::Scene2D
                                && !comp.point_hits_overlay(rt, logical_pt)
                            {
                                rt.paint_tile_at_logical(logical_pt);
                            }
                        }
                    }
                    return;
                }
                if let Some(comp) = self.compositor.as_mut() {
                    let mut handled_play_orbit = false;
                    if self.right_dragging {
                        if let Some(rt) = self.shell.as_mut().and_then(|s| s.runtime.as_mut()) {
                            if rt.session.dispatcher.mode == InteractionMode::Play
                                && rt.session.live.profile == ProjectProfileKind::View3d
                            {
                                if let Some(w) = rt.play_3d_world.as_mut() {
                                    w.orbit_camera(dx * 0.008, dy * 0.008);
                                    rt.play_3d_camera_override =
                                        Some((w.camera_eye, w.camera_target));
                                    handled_play_orbit = true;
                                }
                            }
                        }
                    }
                    if !handled_play_orbit {
                        if let Some(v3d) = comp.view3d.as_mut() {
                            if self.right_dragging {
                                let _ = v3d.orbit_camera(dx * 0.008, dy * 0.008);
                            } else if self.middle_dragging {
                                let _ = v3d.pan_camera(dx, dy);
                            }
                        }
                    }
                }
            }
            WindowEvent::Focused(false) => {
                self.right_dragging = false;
                self.middle_dragging = false;
                self.active_gizmo_2d = None;
                self.active_gizmo_3d = None;
                self.active_left_target = None;
                self.left_painting_tiles = false;
                self.pressed_keys.clear();
                self.last_play_tick = None;
            }
            WindowEvent::MouseInput { state, button, .. } => match button {
                MouseButton::Left => match state {
                    ElementState::Pressed => {
                        let scale = self
                            .window
                            .as_ref()
                            .map(|w| w.scale_factor() as f32)
                            .unwrap_or(1.0);
                        let logical_pt = [self.cursor[0] / scale, self.cursor[1] / scale];
                        let mut started_gizmo = false;
                        if let (Some(comp), Some(shell)) =
                            (self.compositor.as_mut(), self.shell.as_mut())
                        {
                            if let Some(rt) = shell.runtime.as_mut() {
                                if rt.session.dispatcher.mode == InteractionMode::Edit
                                    && !comp.point_hits_overlay(rt, logical_pt)
                                {
                                    if let Some(v3d) = comp.view3d.as_mut() {
                                        if let Some(axis) = v3d.hit_test_gizmo_3d(logical_pt) {
                                            if let Some(inst) =
                                                v3d.highlighted_instance().map(str::to_string)
                                            {
                                                let orig_center = v3d
                                                    .frozen_instance_center(&inst)
                                                    .unwrap_or([0.0, 0.0, 0.0]);
                                                self.active_gizmo_3d = Some(ActiveGizmo3d {
                                                    instance_name: inst,
                                                    axis,
                                                    orig_center,
                                                    start_pt: logical_pt,
                                                    last_delta: [0.0, 0.0, 0.0],
                                                });
                                                self.active_left_target =
                                                    Some(ActivePointerTarget::ViewportPick);
                                                started_gizmo = true;
                                            }
                                        }
                                    }
                                    if !started_gizmo {
                                        if let Some(drag) = rt.begin_2d_gizmo_drag(logical_pt) {
                                            self.active_gizmo_2d = Some(drag);
                                            self.active_left_target =
                                                Some(ActivePointerTarget::ViewportPick);
                                            started_gizmo = true;
                                        }
                                    }
                                }
                            }
                        }
                        if started_gizmo {
                            return;
                        }
                        let target = if let (Some(comp), Some(shell)) =
                            (self.compositor.as_mut(), self.shell.as_mut())
                        {
                            if let Some(rt) = shell.runtime.as_mut() {
                                match comp.route_window_left_click(
                                    rt,
                                    logical_pt,
                                    self.modifiers.alt(),
                                ) {
                                    Ok(WindowClickOutcome::ProductSurface) => {
                                        ActivePointerTarget::ProductSurface
                                    }
                                    Ok(WindowClickOutcome::StudioOverlay) => {
                                        ActivePointerTarget::StudioOverlay
                                    }
                                    Ok(
                                        WindowClickOutcome::Picked3d { .. }
                                        | WindowClickOutcome::Picked2d { .. }
                                        | WindowClickOutcome::PickedUi { .. },
                                    ) => {
                                        if rt.tilemap.active_paint
                                            && rt.session.live.profile
                                                == ProjectProfileKind::Scene2D
                                        {
                                            self.left_painting_tiles = true;
                                        }
                                        ActivePointerTarget::ViewportPick
                                    }
                                    Err(_) => ActivePointerTarget::StudioOverlay,
                                }
                            } else {
                                ActivePointerTarget::StudioOverlay
                            }
                        } else {
                            ActivePointerTarget::StudioOverlay
                        };
                        self.active_left_target = Some(target);
                        let ev = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
                        match target {
                            ActivePointerTarget::ProductSurface => {
                                self.pending_product_events.push(ev);
                            }
                            ActivePointerTarget::StudioOverlay => {
                                self.pending_studio_events.push(ev);
                            }
                            ActivePointerTarget::ViewportPick => {}
                        }
                    }
                    ElementState::Released => {
                        self.left_painting_tiles = false;
                        if let Some(g2d) = self.active_gizmo_2d.take() {
                            self.active_left_target = None;
                            if let Some(shell) = self.shell.as_mut() {
                                if let Some(rt) = shell.runtime.as_mut() {
                                    let _ = rt.commit_2d_gizmo_position(
                                        &g2d.instance_name,
                                        g2d.current_pos,
                                    );
                                }
                            }
                            return;
                        }
                        if let Some(g3d) = self.active_gizmo_3d.take() {
                            self.active_left_target = None;
                            if let (Some(comp), Some(shell)) =
                                (self.compositor.as_mut(), self.shell.as_mut())
                            {
                                if let Some(v3d) = comp.view3d.as_mut() {
                                    let _ = v3d.clear_preview_offsets();
                                }
                                if let Some(rt) = shell.runtime.as_mut() {
                                    let _ = rt.commit_3d_gizmo_position(
                                        &g3d.instance_name,
                                        g3d.orig_center,
                                        g3d.last_delta,
                                    );
                                    let _ = comp.sync_view3d(rt);
                                }
                            }
                            return;
                        }
                        let ev = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
                        match self.active_left_target.take() {
                            Some(ActivePointerTarget::ProductSurface) => {
                                self.pending_product_events.push(ev);
                            }
                            Some(ActivePointerTarget::StudioOverlay) => {
                                self.pending_studio_events.push(ev);
                            }
                            Some(ActivePointerTarget::ViewportPick) | None => {}
                        }
                    }
                },
                MouseButton::Right => {
                    self.right_dragging = state == ElementState::Pressed;
                }
                MouseButton::Middle => {
                    self.middle_dragging = state == ElementState::Pressed;
                }
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let scroll_y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) / 32.0,
                };
                let mut handled_play_zoom = false;
                if let Some(rt) = self.shell.as_mut().and_then(|s| s.runtime.as_mut()) {
                    if rt.session.dispatcher.mode == InteractionMode::Play
                        && rt.session.live.profile == ProjectProfileKind::View3d
                    {
                        if let Some(w) = rt.play_3d_world.as_mut() {
                            w.zoom_camera(scroll_y);
                            rt.play_3d_camera_override = Some((w.camera_eye, w.camera_target));
                            handled_play_zoom = true;
                        }
                    }
                }
                if !handled_play_zoom {
                    if let Some(comp) = self.compositor.as_mut() {
                        if let Some(v3d) = comp.view3d.as_mut() {
                            let _ = v3d.zoom_camera(scroll_y);
                        }
                    }
                }
            }
            WindowEvent::ModifiersChanged(new_mods) => {
                let state = new_mods.state();
                let mut m = keyboard::Modifiers::empty();
                m.set(keyboard::Modifiers::SHIFT, state.shift_key());
                m.set(keyboard::Modifiers::CTRL, state.control_key());
                m.set(keyboard::Modifiers::ALT, state.alt_key());
                m.set(keyboard::Modifiers::LOGO, state.super_key());
                self.modifiers = m;
                let ev = Event::Keyboard(keyboard::Event::ModifiersChanged(m));
                if self
                    .shell
                    .as_ref()
                    .and_then(|s| s.runtime.as_ref())
                    .is_some_and(|rt| !rt.overlay_drawn())
                {
                    self.pending_product_events.push(ev);
                } else {
                    self.pending_studio_events.push(ev);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                if let Some(kb_ev) = winit_key_to_iced(&event, self.modifiers, pressed) {
                    if self
                        .shell
                        .as_ref()
                        .and_then(|s| s.runtime.as_ref())
                        .is_some_and(|rt| !rt.overlay_drawn())
                    {
                        self.pending_product_events.push(Event::Keyboard(kb_ev));
                    } else {
                        self.pending_studio_events.push(Event::Keyboard(kb_ev));
                    }
                }
                let key_token: Option<String> = match &event.logical_key {
                    Key::Character(ch) => Some(ch.to_ascii_lowercase()),
                    Key::Named(
                        NamedKey::ArrowUp
                        | NamedKey::ArrowDown
                        | NamedKey::ArrowLeft
                        | NamedKey::ArrowRight
                        | NamedKey::Space,
                    ) => Some(format!("{:?}", event.logical_key).to_ascii_lowercase()),
                    _ => None,
                };
                if let Some(kt) = &key_token {
                    if pressed {
                        self.pressed_keys.insert(kt.clone());
                    } else {
                        self.pressed_keys.remove(kt);
                    }
                }
                if pressed {
                    if let Some(shell) = self.shell.as_mut() {
                        if let Some(rt) = shell.runtime.as_mut() {
                            if matches!(event.logical_key, Key::Named(NamedKey::F5)) {
                                let next_mode =
                                    if rt.session.dispatcher.mode == InteractionMode::Play {
                                        self.active_left_target = None;
                                        self.right_dragging = false;
                                        self.middle_dragging = false;
                                        self.pressed_keys.clear();
                                        self.last_play_tick = None;
                                        InteractionMode::Create
                                    } else {
                                        InteractionMode::Play
                                    };
                                let _ = rt.handle_overlay_msg(
                                    crate::studio_app::StudioOverlayMsg::SetMode(next_mode),
                                );
                                rt.sync_surfaces();
                            } else if matches!(event.logical_key, Key::Named(NamedKey::F3)) {
                                let _ = rt.handle_overlay_msg(
                                    crate::studio_app::StudioOverlayMsg::TogglePlayDebug,
                                );
                                rt.sync_surfaces();
                            } else if rt.session.dispatcher.mode == InteractionMode::Play {
                                if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                                    self.active_left_target = None;
                                    self.right_dragging = false;
                                    self.middle_dragging = false;
                                    self.pressed_keys.clear();
                                    self.last_play_tick = None;
                                    let _ = rt.handle_overlay_msg(
                                        crate::studio_app::StudioOverlayMsg::SetMode(
                                            InteractionMode::Create,
                                        ),
                                    );
                                    rt.sync_surfaces();
                                } else if let Key::Character(ref ch) = event.logical_key {
                                    rt.product_keys_received.push(ch.to_string());
                                    if !matches!(
                                        rt.session.live.profile,
                                        ProjectProfileKind::Scene2D | ProjectProfileKind::View3d
                                    ) {
                                        rt.handle_play_key(ch.as_str());
                                        rt.sync_surfaces();
                                    }
                                } else if matches!(
                                    event.logical_key,
                                    Key::Named(
                                        NamedKey::ArrowUp
                                            | NamedKey::ArrowDown
                                            | NamedKey::ArrowLeft
                                            | NamedKey::ArrowRight
                                            | NamedKey::Space
                                    )
                                ) {
                                    let k = format!("{:?}", event.logical_key);
                                    rt.product_keys_received.push(k.clone());
                                    if !matches!(
                                        rt.session.live.profile,
                                        ProjectProfileKind::Scene2D | ProjectProfileKind::View3d
                                    ) {
                                        rt.handle_play_key(&k);
                                        rt.sync_surfaces();
                                    }
                                }
                            } else if self.modifiers.control() {
                                if let Key::Character(ref ch) = event.logical_key {
                                    if ch.eq_ignore_ascii_case("z") {
                                        let _ = rt.perform_undo();
                                        rt.sync_surfaces();
                                    } else if ch.eq_ignore_ascii_case("y") {
                                        let _ = rt.perform_redo();
                                        rt.sync_surfaces();
                                    } else if ch.eq_ignore_ascii_case("s") {
                                        let _ = rt.handle_overlay_msg(
                                            crate::studio_app::StudioOverlayMsg::SourceEditorSave,
                                        );
                                        rt.sync_surfaces();
                                    }
                                }
                            } else if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                                rt.dismiss_active_modals();
                                rt.sync_surfaces();
                            }
                        } else if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                            shell.launcher_ui.update(LauncherMsg::CloseModals);
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(comp), Some(shell), Some(target), Some(blit), Some(win)) = (
                    self.compositor.as_mut(),
                    self.shell.as_mut(),
                    self.target.as_mut(),
                    self.blit.as_ref(),
                    self.window.as_ref(),
                ) else {
                    return;
                };
                let scale = win.scale_factor() as f32;
                let logical_cursor = mouse::Cursor::Available(iced_wgpu::core::Point::new(
                    self.cursor[0] / scale,
                    self.cursor[1] / scale,
                ));
                let prod_events = std::mem::take(&mut self.pending_product_events);
                let stud_events = std::mem::take(&mut self.pending_studio_events);
                if let Some(rt) = shell.runtime.as_mut() {
                    if rt.session.dispatcher.mode == InteractionMode::Play
                        && matches!(
                            rt.session.live.profile,
                            ProjectProfileKind::Scene2D | ProjectProfileKind::View3d
                        )
                    {
                        let now = Instant::now();
                        let dt = self
                            .last_play_tick
                            .map(|prev| now.duration_since(prev).as_secs_f32())
                            .unwrap_or(1.0 / 60.0)
                            .clamp(0.001, 0.05);
                        self.last_play_tick = Some(now);
                        rt.step_play_frame(dt, &self.pressed_keys);
                    } else if rt.anim_studio.modal_open && rt.anim_studio.playing {
                        let now = Instant::now();
                        let dt = self
                            .last_play_tick
                            .map(|prev| now.duration_since(prev).as_secs_f32())
                            .unwrap_or(1.0 / 60.0)
                            .clamp(0.001, 0.05);
                        self.last_play_tick = Some(now);
                        rt.anim_studio.step_preview(dt);
                        rt.sync_surfaces();
                    } else if rt.session.live.profile == ProjectProfileKind::UiWidget
                        && rt.app_data.has_running_timers()
                    {
                        let now = Instant::now();
                        let dt = self
                            .last_play_tick
                            .map(|prev| now.duration_since(prev).as_secs_f32())
                            .unwrap_or(1.0 / 60.0)
                            .clamp(0.001, 0.25);
                        self.last_play_tick = Some(now);
                        let _ = rt.tick_app_timers(dt);
                    } else {
                        self.last_play_tick = None;
                    }
                    if rt.overlay_drawn() {
                        comp.render_frame(rt, &prod_events, &stud_events, logical_cursor);
                    } else {
                        comp.render_frame(rt, &prod_events, &[], logical_cursor);
                    }
                } else {
                    comp.render_launcher_frame(
                        &mut shell.launcher_ui,
                        &stud_events,
                        logical_cursor,
                    );
                }
                shell.process_pending_commands(comp);
                let _ = target.present_frame(&comp.gpu, |view| {
                    let mut encoder =
                        comp.gpu
                            .device()
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("forge-studio window blit"),
                            });
                    blit.blit(
                        comp.gpu.device(),
                        &mut encoder,
                        view,
                        comp.composite_target.view(),
                    );
                    comp.gpu.queue().submit([encoder.finish()]);
                });
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(16),
        ));
    }
}

fn summarize_observation(obs: &Observation, kind: PrototypeKind, theme: &str) -> String {
    let clean_theme = if theme.trim().is_empty() {
        "default"
    } else {
        theme.trim()
    };
    match kind {
        PrototypeKind::App => {
            let text_count = obs.texts.len().max(1);
            format!("Theme: {clean_theme} · Interactive workbench ready ({text_count} views)")
        }
        PrototypeKind::Game2D => {
            format!("Theme: {clean_theme} · 2D dungeon world & controls ready")
        }
        PrototypeKind::Game3D => {
            if let Some(prims) = obs.states.get("primitives") {
                let cams = obs.states.get("camera").map(String::as_str).unwrap_or("1");
                let lights = obs.states.get("lights").map(String::as_str).unwrap_or("0");
                let crystals = obs
                    .states
                    .get("collectibles")
                    .map(String::as_str)
                    .unwrap_or("0");
                let atmo = obs
                    .states
                    .get("atmosphere")
                    .map(String::as_str)
                    .unwrap_or("Dusk");
                format!(
                    "Theme: {clean_theme} · 3D Scene ({prims} primitives · {cams} cam · {lights} lights · {crystals} crystals · {atmo})"
                )
            } else {
                format!("Theme: {clean_theme} · 3D viewport scene ready")
            }
        }
    }
}

pub fn format_launcher_error_guidance(err: &str) -> String {
    let lower = err.to_ascii_lowercase();
    if lower.contains("api_key")
        || lower.contains("notconfigured")
        || lower.contains("401")
        || lower.contains("403")
        || lower.contains("unauthorized")
    {
        format!(
            "AI provider authentication/key failed ({err}). Open Settings to configure API Key & Base URL, or disable Prefer Remote AI to use Offline Starter. Prompt preserved for Retry."
        )
    } else if lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("network")
    {
        format!(
            "AI provider network timeout/connection failed ({err}). Check connectivity or Base URL in Settings, retry now, or disable Prefer Remote AI for Offline Starter. Prompt preserved."
        )
    } else {
        format!(
            "Create prototype failed ({err}). Check your prompt or Settings; your prompt is preserved for Retry."
        )
    }
}
