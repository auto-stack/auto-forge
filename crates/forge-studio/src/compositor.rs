//! GPU compositor owning `GpuDevice`, `IcedSurface`s, `PortalQuadPipeline`, `FullScreenBlit`,
//! [`StudioShell`] (`Launcher` <-> `Workspace`), and headless / windowed runners for `auto-forge.exe`.

mod redraw;
#[cfg(all(test, target_os = "windows"))]
mod window_tests;

use crate::canvas2d::{apply_gizmo_2d_drag, world_to_canvas, Gizmo2dDrag};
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
use crate::studio_app::{StudioModeLabel, StudioOverlayMsg, StudioRuntime};
use agp::host::iced_surface::{IcedSurface, SurfaceUi};
use agp::renderer::capture::{capture_png, sha256_hex};
use agp::renderer::composition::{FullScreenBlit, PortalQuadPipeline};
use agp::renderer::error::RendererError;
use agp::renderer::{GpuDevice, OffscreenTarget, WindowTarget};
use forge_agent::{
    AgentPort, CancelToken, Proposal, ProposalFilePatch, ProviderReply, ReplayProvider, ReplayStep,
};
use forge_app::{
    ForgeAppError, InteractionMode, PrototypeCoordinator, PrototypeError, PrototypeKind,
    RecentProjectEntry, RecentProjectsStore,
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
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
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
            let readonly_reason = match source_key
                .as_ref()
                .and_then(|key| runtime.session.project.source_index.get(key))
            {
                Some(entry) => entry.readonly_reason.clone(),
                None => Some("No stable source binding for this instance".into()),
            };
            let sel = Selection {
                project_id: runtime.session.project.revision.project_id.clone(),
                revision_seq: runtime.session.project.revision.seq,
                session_id: runtime.session.live.session_id,
                frame_seq: runtime.session.live.frame_seq,
                source_key: source_key.clone(),
                instance_path: vec![instance_name.clone()],
                is_readonly: readonly_reason.is_some(),
                readonly_reason,
            };
            runtime.session.inspector = Some(runtime.session.build_inspector(&sel));
            runtime.session.selection = Some(sel);
            runtime.last_selected_key = source_key;
            v3d.set_highlighted_instance(Some(&instance_name))?;
            runtime.sync_surfaces();
            Ok((Some(instance_name), "studio_overlay".to_string(), None))
        }
        View3dGpuPickOutcome::SkyOrEmpty | View3dGpuPickOutcome::OutOfBounds => {
            runtime.clear_selection();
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
        let error = self.close_workspace().err();
        self.clear_pending_trial();
        compositor.clear_view3d();
        self.launcher_ui.show_projects = false;
        self.launcher_ui.show_settings = false;
        self.launcher_ui.status_message = error.unwrap_or_default();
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
                    job_id,
                } => {
                    if self.pending_trial.as_ref().map(|t| &t.request_id) != Some(&job_id) {
                        continue;
                    }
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
            if let Err(err) = rt.apply_surface_messages() {
                rt.report_surface_error(err.to_string());
                rt.sync_surfaces();
            }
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

    fn close_workspace(&mut self) -> Result<(), String> {
        let Some(mut rt) = self.runtime.take() else {
            return Ok(());
        };
        let saved = rt.flush_app_timers();
        rt.session.close();
        saved.map_err(|e| format!("Could not save app timers: {e}"))
    }

    pub fn close(mut self) {
        if let Err(error) = self.close_workspace() {
            eprintln!("{error}");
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
            v3d.set_scale_factor(self.product_surface.scale_factor());
            if v3d.target_view().width != self.width || v3d.target_view().height != self.height {
                v3d.resize(self.width, self.height)?;
            }
            let in_play = runtime.session.dispatcher.mode == InteractionMode::Play;
            let target_hl = if in_play {
                None
            } else {
                runtime.selected_instance_name()
            };
            v3d.set_gizmo_enabled(
                runtime.session.dispatcher.mode == InteractionMode::Edit
                    && !runtime.overlay_ui.read_only,
            )?;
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
                    v3d.set_play_camera(eye, target)?;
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
        if runtime.modal_open() {
            let size = self.studio_surface.logical_size();
            return vec![[0., 0., size.width, size.height]];
        }
        let ids = [
            "studio-error",
            "studio-toolkit",
            "studio-commands",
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
        let bounds =
            crate::product_pick::visible_bounds(&mut self.studio_surface, &runtime.overlay_ui);
        ids.iter()
            .filter_map(|wid| {
                bounds
                    .get(&Id::from(*wid))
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
        // A clean Create surface still owns edit gestures. Only Play bypasses them.
        if runtime.session.dispatcher.mode == InteractionMode::Play {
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

        let size = self.product_surface.logical_size();
        runtime.overlay_ui.logical_size = [size.width, size.height];
        let is_pick_gesture = runtime.session.dispatcher.mode == InteractionMode::Edit || alt_held;
        // Changing targets must not trigger Escape's reject-preview or exit-Edit actions.
        runtime.release_toolkit();
        if runtime.session.live.profile == ProjectProfileKind::UiWidget {
            // A visible product menu owns its buttons and the outside dismissal click.
            // Picking a component explicitly dismisses the menu instead.
            if runtime.product_ui.select_menu.active.is_some() {
                if !is_pick_gesture {
                    return Ok(WindowClickOutcome::ProductSurface);
                }
                runtime.product_ui.select_menu.active = None;
            }
            let target = crate::product_pick::at(&mut self.product_surface, runtime, logical_pt);
            if is_pick_gesture || target.as_ref().is_some_and(|hit| hit.passive()) {
                let selected = runtime.pick_component(target);
                runtime.overlay_ui.anchor = runtime.component_hit.as_ref().map(|hit| {
                    let b = hit.bounds;
                    [b.x, b.y, b.width, b.height]
                });
                return Ok(WindowClickOutcome::PickedUi { selected });
            }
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
            self.refresh_toolkit_anchor(runtime);
            return Ok(WindowClickOutcome::Picked3d { instance });
        }

        if runtime.session.live.profile == ProjectProfileKind::Scene2D {
            let instance = runtime.pick_2d_canvas_at(logical_pt);
            self.refresh_toolkit_anchor(runtime);
            return Ok(WindowClickOutcome::Picked2d { instance });
        }

        Ok(WindowClickOutcome::ProductSurface)
    }

    /// A stationary secondary click picks a component, or opens commands on empty space.
    /// Orbit drags are consumed by the native window before this path.
    pub fn route_window_right_click(
        &mut self,
        runtime: &mut StudioRuntime,
        logical_pt: [f32; 2],
    ) -> Result<WindowClickOutcome, StudioError> {
        if runtime.session.dispatcher.mode == InteractionMode::Play {
            return Ok(WindowClickOutcome::ProductSurface);
        }
        if runtime.tilemap.active_paint || self.point_hits_overlay(runtime, logical_pt) {
            return Ok(WindowClickOutcome::StudioOverlay);
        }
        let picked = self.route_window_left_click(runtime, logical_pt, true)?;
        match picked {
            WindowClickOutcome::PickedUi { selected: None }
            | WindowClickOutcome::Picked2d { instance: None }
            | WindowClickOutcome::Picked3d { instance: None } => {
                runtime.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)?;
                Ok(WindowClickOutcome::StudioOverlay)
            }
            other => Ok(other),
        }
    }

    /// Use the frame's clipped widget bounds or its current scene projection.
    fn refresh_toolkit_anchor(&mut self, rt: &mut StudioRuntime) {
        let size = self.product_surface.logical_size();
        rt.overlay_ui.logical_size = [size.width, size.height];
        let previous = rt.overlay_ui.anchor.take();
        if rt.session.dispatcher.mode == InteractionMode::Play || rt.session.selection.is_none() {
            return;
        }
        let anchor = match rt.session.live.profile {
            ProjectProfileKind::UiWidget => {
                let member = rt
                    .component_hit
                    .as_ref()
                    .map(|hit| hit.member.as_slice())
                    .or_else(|| {
                        rt.last_selected_key
                            .as_ref()
                            .map(|key| key.member_path.as_slice())
                    });
                let hit = member.and_then(|member| {
                    crate::product_pick::components(&mut self.product_surface, rt)
                        .into_iter()
                        .find(|hit| hit.member == member)
                });
                hit.map(|hit| {
                    let rect = hit.bounds;
                    rt.component_hit = Some(hit);
                    rect
                })
            }
            ProjectProfileKind::Scene2D => rt.selected_instance_name().and_then(|name| {
                let ui = &rt.product_ui;
                let shape = ui
                    .scene_shapes
                    .iter()
                    .find(|s| s.visible && s.instance_name == name)?;
                let [x, y] = ui
                    .gizmo_preview_pos
                    .as_ref()
                    .filter(|(id, _)| id == name)
                    .map_or([shape.x, shape.y], |(_, pos)| *pos);
                let center = world_to_canvas(x, y, &ui.viewport, size);
                let width = (shape.width * ui.viewport.zoom).max(6.0);
                let height = (shape.height * ui.viewport.zoom).max(6.0);
                Some(iced_wgpu::core::Rectangle {
                    x: center.x - width * 0.5,
                    y: center.y - height * 0.5,
                    width,
                    height,
                })
            }),
            ProjectProfileKind::View3d => rt.selected_instance_name().and_then(|name| {
                let [x, y, width, height] = self.view3d.as_ref()?.selection_rect(name)?;
                Some(iced_wgpu::core::Rectangle {
                    x,
                    y,
                    width,
                    height,
                })
            }),
        };
        let viewport = iced_wgpu::core::Rectangle::new(Point::ORIGIN, size);
        rt.overlay_ui.anchor = anchor
            .and_then(|rect| rect.intersection(&viewport))
            .map(|b| [b.x, b.y, b.width, b.height]);
        if previous.is_some() && rt.overlay_ui.anchor.is_none() && !rt.modal_open() {
            rt.release_toolkit();
        }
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
                        let logical = self.product_surface.logical_size();
                        let px = norm_x.clamp(0.0, 1.0) * logical.width;
                        let py = norm_y.clamp(0.0, 1.0) * logical.height;
                        let outcome = v3d.pick_at_logical_point(
                            px,
                            py,
                            runtime.session.project.revision.seq,
                            &occluders,
                        )?;
                        let (_, r, e) = apply_view3d_pick_outcome(runtime, v3d, outcome)?;
                        self.refresh_toolkit_anchor(runtime);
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
                runtime.overlay_ui.logical_size = [w as f32, h as f32];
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
        if self.product_surface.scale_factor() != scale {
            let product = IcedSurface::new(&self.gpu, logical, scale)?;
            let studio = IcedSurface::new(&self.gpu, logical, scale)?;
            self.product_surface = product;
            self.studio_surface = studio;
        } else {
            self.product_surface.resize(&self.gpu, logical)?;
            self.studio_surface.resize(&self.gpu, logical)?;
        }
        self.composite_target.resize(&self.gpu, width, height)?;
        if let Some(v3d) = self.view3d.as_mut() {
            v3d.set_scale_factor(scale);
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
        self.product_surface.last_change = Default::default();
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
            && (runtime.product_ui.play_hud_line.is_some()
                || runtime.product_ui.play_3d_banner.is_some()
                || runtime.play_debug.enabled);
        if !has_view3d || draw_3d_play_hud {
            if runtime.product_ui.select_menu.active.is_none() {
                if let Some(point) = cursor.position() {
                    runtime.product_ui.select_menu.cursor = point;
                }
            }
            let _ = self
                .product_surface
                .frame(&mut runtime.product_ui, product_events, cursor);
        } else {
            self.product_surface.last_change = Default::default();
        }
        self.refresh_toolkit_anchor(runtime);
        if runtime.overlay_drawn() {
            let _ = self
                .studio_surface
                .frame(&mut runtime.overlay_ui, studio_events, cursor);
        } else {
            self.studio_surface.last_change = Default::default();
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
    let mut app = WindowedStudioApp::new(args)?;
    let event_loop = EventLoop::new().map_err(|e| StudioError::EventLoop(e.to_string()))?;
    let result = event_loop.run_app(&mut app);
    app.close_shell();
    result.map_err(|e| StudioError::EventLoop(e.to_string()))
}

pub fn winit_key_to_iced(
    event: &winit::event::KeyEvent,
    modifiers: keyboard::Modifiers,
    pressed: bool,
) -> Option<keyboard::Event> {
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    let key = iced_winit::conversion::key(event.key_without_modifiers());
    let modified_key = iced_winit::conversion::key(event.logical_key.clone());
    let physical_key = iced_winit::conversion::physical_key(event.physical_key);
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
            key,
            modified_key,
            physical_key,
            location,
            modifiers,
            text,
            repeat: event.repeat,
        })
    } else {
        Some(keyboard::Event::KeyReleased {
            key,
            modified_key,
            physical_key,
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
    right_pick_start: Option<[f32; 2]>,
    middle_dragging: bool,
    active_gizmo_2d: Option<Gizmo2dDrag>,
    active_gizmo_3d: Option<ActiveGizmo3d>,
    modifiers: keyboard::Modifiers,
    active_left_target: Option<ActivePointerTarget>,
    keyboard_target: Option<ActivePointerTarget>,
    ime: WindowIme,
    pending_product_events: Vec<Event>,
    pending_studio_events: Vec<Event>,
    pressed_keys: BTreeSet<String>,
    last_play_tick: Option<Instant>,
    schedule: redraw::FrameSchedule,
    cursor_inside: bool,
    left_painting_tiles: bool,
}

impl StudioShell {
    fn update_logical_size(&mut self, width: u32, height: u32, scale: f32) {
        let w = width as f32 / scale;
        let h = height as f32 / scale;
        self.width = w.round().max(1.0) as u32;
        self.height = h.round().max(1.0) as u32;
        if let Some(rt) = self.runtime.as_mut() {
            rt.width = self.width;
            rt.height = self.height;
            rt.overlay_ui.logical_size = [w, h];
            rt.session.viewport.width = w;
            rt.session.viewport.height = h;
            rt.session.viewport.scale_factor = scale;
            if let Some(saved) = rt.pre_play_viewport.as_mut() {
                saved.width = w;
                saved.height = h;
                saved.scale_factor = scale;
            }
            rt.sync_surfaces();
        }
    }

    fn input_context(&self) -> (Option<InteractionMode>, bool) {
        match self.runtime.as_ref() {
            Some(rt) => (Some(rt.session.dispatcher.mode), rt.modal_open()),
            None => (
                None,
                self.launcher_ui.show_projects || self.launcher_ui.show_settings,
            ),
        }
    }
}

impl StudioRuntime {
    fn release_toolkit(&mut self) {
        self.overlay_ui.surface_error = None;
        if self.overlay_ui.command_open
            || self.overlay_ui.ai_open
            || self.session.selection.is_some()
            || self.workbench.open
        {
            self.clear_selection();
            self.overlay_ui.command_open = false;
            self.overlay_ui.ai_open = false;
            self.workbench.open = false;
            self.sync_surfaces();
        }
    }

    /// The native window and smoke scripts use the same shortcut gate.
    pub(crate) fn handle_toolkit_shortcut(
        &mut self,
        key: &str,
        ctrl: bool,
    ) -> Result<bool, ForgeAppError> {
        if self.session.dispatcher.mode == InteractionMode::Play || self.modal_open() {
            return Ok(false);
        }
        if (!ctrl && key.eq_ignore_ascii_case("F10")) || (ctrl && key.eq_ignore_ascii_case("k")) {
            self.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)?;
            return Ok(true);
        }
        Ok(false)
    }

    /// All input classes use the same modal boundary, independent of widget bounds.
    pub fn modal_open(&self) -> bool {
        self.active_modal_id().is_some()
    }

    fn active_modal_id(&self) -> Option<&'static str> {
        if self.session.dispatcher.mode == InteractionMode::Play {
            return None;
        }
        [
            (self.authoring.scope_modal.is_some(), "studio-scope-modal"),
            (self.session.pending_reset.is_some(), "studio-inspector"),
            (self.export_modal.open, "studio-export-modal"),
            (self.overlay_ui.settings_open, "studio-settings-modal"),
            (self.tilemap.tileset_modal_open, "tileset-studio-modal"),
            (self.anim_studio.modal_open, "anim-studio-modal"),
            (self.char_studio.foundry_open, "char-foundry-modal"),
            (self.char_studio.wardrobe_open, "wardrobe-studio-modal"),
            (self.rig_studio.modal_open, "rig-studio-modal"),
            (self.fx_studio.fx_modal_open, "fx-studio-modal"),
            (self.gameplay3d_studio.modal_open, "gameplay3d-studio-modal"),
            (self.fx_studio.input_modal_open, "inputmap-modal"),
            (self.overlay_ui.studios_menu_open, "studio-studios-menu"),
        ]
        .into_iter()
        .find_map(|(open, id)| open.then_some(id))
    }
}

impl StudioCompositor {
    fn source_save_shortcut(
        &mut self,
        rt: &StudioRuntime,
        receiver: ActivePointerTarget,
    ) -> Option<StudioOverlayMsg> {
        (receiver == ActivePointerTarget::StudioOverlay
            && rt.workbench.open
            && rt.workbench.tab == crate::workbench::WorkbenchTab::Files
            && rt.workbench.editor_dirty
            && self
                .studio_surface
                .is_focused(&rt.overlay_ui, Id::from("source-editor-focus")))
        .then_some(StudioOverlayMsg::SourceEditorSave)
    }
}

fn game_key_token(key: &Key) -> Option<String> {
    let named = match key {
        Key::Named(NamedKey::ArrowUp) => "ArrowUp",
        Key::Named(NamedKey::ArrowDown) => "ArrowDown",
        Key::Named(NamedKey::ArrowLeft) => "ArrowLeft",
        Key::Named(NamedKey::ArrowRight) => "ArrowRight",
        Key::Named(NamedKey::Space) => "Space",
        Key::Named(NamedKey::Enter) => "Enter",
        Key::Named(NamedKey::Tab) => "Tab",
        Key::Named(NamedKey::Shift) => "ShiftLeft",
        Key::Named(NamedKey::Control) => "ControlLeft",
        Key::Character(ch) if ch.as_str() == " " => "Space",
        Key::Character(ch) => return Some(ch.to_ascii_lowercase()),
        _ => return None,
    };
    Some(named.to_owned())
}

fn logical_scroll(delta: MouseScrollDelta, scale: f32) -> mouse::ScrollDelta {
    match delta {
        MouseScrollDelta::LineDelta(x, y) => mouse::ScrollDelta::Lines { x, y },
        MouseScrollDelta::PixelDelta(pos) => mouse::ScrollDelta::Pixels {
            x: pos.x as f32 / scale,
            y: pos.y as f32 / scale,
        },
    }
}

#[derive(Default)]
struct WindowIme {
    allowed: bool,
    composing: bool,
    committed: Option<String>,
}

impl WindowIme {
    fn convert(&mut self, event: Ime) -> Option<Event> {
        if !self.allowed {
            return None;
        }
        self.composing = matches!(&event, Ime::Preedit(text, _) if !text.is_empty());
        if let Ime::Commit(text) = &event {
            self.committed = Some(text.clone());
        }
        iced_winit::conversion::window_event(WindowEvent::Ime(event), 1.0, Default::default())
    }

    fn consumes_key(&mut self, text: Option<&str>) -> bool {
        // Some native IMEs report a character event immediately after committing text.
        self.composing
            || self
                .committed
                .take()
                .is_some_and(|value| Some(value.as_str()) == text)
    }
}

fn keyboard_receiver(
    mode: Option<InteractionMode>,
    modal: bool,
    target: Option<ActivePointerTarget>,
) -> ActivePointerTarget {
    match mode {
        None => ActivePointerTarget::StudioOverlay,
        Some(InteractionMode::Play) => ActivePointerTarget::ProductSurface,
        Some(_) if modal => ActivePointerTarget::StudioOverlay,
        Some(_) => target.unwrap_or(ActivePointerTarget::ProductSurface),
    }
}

impl WindowedStudioApp {
    fn new(args: &StudioCliArgs) -> Result<Self, StudioError> {
        let shell = StudioShell::open_from_args(args)?;
        Ok(Self {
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
            right_pick_start: None,
            middle_dragging: false,
            active_gizmo_2d: None,
            active_gizmo_3d: None,
            modifiers: keyboard::Modifiers::default(),
            active_left_target: None,
            keyboard_target: None,
            ime: WindowIme::default(),
            pending_product_events: Vec::new(),
            pending_studio_events: Vec::new(),
            pressed_keys: BTreeSet::new(),
            last_play_tick: None,
            schedule: redraw::FrameSchedule::default(),
            cursor_inside: false,
            left_painting_tiles: false,
        })
    }
    fn keyboard_receiver(&self) -> ActivePointerTarget {
        let rt = self.shell.as_ref().and_then(|s| s.runtime.as_ref());
        keyboard_receiver(
            rt.map(|r| r.session.dispatcher.mode),
            rt.is_some_and(StudioRuntime::modal_open),
            self.keyboard_target,
        )
    }

    fn send_to(&mut self, target: ActivePointerTarget, event: Event) {
        match target {
            ActivePointerTarget::ProductSurface => self.pending_product_events.push(event),
            ActivePointerTarget::StudioOverlay => self.pending_studio_events.push(event),
            ActivePointerTarget::ViewportPick => {}
        }
    }

    fn logical_cursor(&self) -> [f32; 2] {
        let scale = self
            .window
            .as_ref()
            .map_or(1.0, |w| w.scale_factor() as f32);
        self.cursor.map(|v| v / scale)
    }

    fn overlay_at(&mut self, pt: [f32; 2]) -> bool {
        let Some(rt) = self.shell.as_ref().and_then(|s| s.runtime.as_ref()) else {
            return true;
        };
        rt.modal_open()
            || self
                .compositor
                .as_mut()
                .is_none_or(|c| c.point_hits_overlay(rt, pt))
    }

    // The toolbar and the dialog share the same surface. Routing to that
    // surface alone would leave controls behind the dialog interactive.
    fn outside_modal(&mut self, pt: [f32; 2]) -> bool {
        let (Some(comp), Some(shell)) = (self.compositor.as_mut(), self.shell.as_ref()) else {
            return false;
        };
        let bounds = match shell.runtime.as_ref() {
            Some(rt) => {
                let Some(id) = rt.active_modal_id() else {
                    return false;
                };
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(id))
            }
            None => {
                let id = if shell.launcher_ui.show_settings {
                    "launcher-settings-modal"
                } else if shell.launcher_ui.show_projects {
                    "launcher-projects-modal"
                } else {
                    return false;
                };
                comp.studio_surface
                    .widget_bounds(&shell.launcher_ui, Id::from(id))
            }
        };
        bounds.is_none_or(|rect| !rect.contains(Point::new(pt[0], pt[1])))
    }

    fn focus_surface(&mut self, target: Option<ActivePointerTarget>) {
        if target == self.keyboard_target && target.is_some() {
            return;
        }
        if let (Some(comp), Some(shell)) = (self.compositor.as_mut(), self.shell.as_ref()) {
            if let Some(rt) = shell.runtime.as_ref() {
                if target != Some(ActivePointerTarget::ProductSurface) {
                    comp.product_surface.unfocus(&rt.product_ui);
                }
                if target != Some(ActivePointerTarget::StudioOverlay) {
                    comp.studio_surface.unfocus(&rt.overlay_ui);
                }
            } else if target.is_none() {
                comp.studio_surface.unfocus(&shell.launcher_ui);
            }
        }
        self.keyboard_target = target;
        if self.ime.allowed {
            if let Some(win) = &self.window {
                win.set_ime_allowed(false);
            }
        }
        self.ime = WindowIme::default();
    }

    fn reset_input(&mut self) {
        self.focus_surface(None);
        self.right_dragging = false;
        self.right_pick_start = None;
        self.middle_dragging = false;
        self.active_gizmo_2d = None;
        self.active_gizmo_3d = None;
        self.active_left_target = None;
        self.left_painting_tiles = false;
        self.pressed_keys.clear();
        self.pending_product_events.clear();
        self.pending_studio_events.clear();
        self.last_play_tick = None;
        if let Some(rt) = self.shell.as_mut().and_then(|s| s.runtime.as_mut()) {
            rt.product_ui.select_menu.active = None;
            rt.session.dispatcher.on_focus_lost();
            rt.product_ui.gizmo_preview_pos = None;
            for code in std::mem::take(&mut rt.input_held_codes) {
                rt.input_state.set_key(&code, false);
            }
        }
        if let Some(v3d) = self.compositor.as_mut().and_then(|c| c.view3d.as_mut()) {
            let _ = v3d.clear_preview_offsets();
        }
    }

    fn handle_key(&mut self, event: &winit::event::KeyEvent) {
        let pressed = event.state == ElementState::Pressed;
        if pressed && self.ime.consumes_key(event.text.as_deref()) {
            return;
        }
        if self.handle_host_key(&event.logical_key, pressed, event.repeat) {
            return;
        }
        let receiver = self.keyboard_receiver();
        if let Some(event) = winit_key_to_iced(event, self.modifiers, pressed) {
            self.send_to(receiver, Event::Keyboard(event));
        }
    }

    // Use the same key path for Windows input and native window regression.
    fn handle_host_key(&mut self, key: &Key, pressed: bool, repeat: bool) -> bool {
        let receiver = self.keyboard_receiver();
        let editing = self.ime.allowed || self.active_left_target == Some(receiver);
        let escape = matches!(key, Key::Named(NamedKey::Escape));
        if let Some(shell) = self.shell.as_mut() {
            if let Some(rt) = shell.runtime.as_mut() {
                if let Some(message) = rt.product_ui.select_menu.key(key) {
                    if pressed {
                        rt.product_ui.update(message);
                    }
                    return true;
                }
                let playing = rt.session.dispatcher.mode == InteractionMode::Play;
                let modal = rt.modal_open();
                if !playing && !modal && !editing && pressed && !repeat {
                    let shortcut = match key {
                        Key::Named(NamedKey::F10) => "F10",
                        Key::Character(ch) => ch.as_str(),
                        _ => "",
                    };
                    if rt
                        .handle_toolkit_shortcut(shortcut, self.modifiers.control())
                        .unwrap_or(false)
                    {
                        self.reset_input();
                        return true;
                    }
                }
                let toggle = !modal && matches!(key, Key::Named(NamedKey::F5));
                if escape || toggle {
                    if pressed && !repeat {
                        if toggle || playing {
                            let mode = if playing {
                                InteractionMode::Create
                            } else {
                                InteractionMode::Play
                            };
                            let _ = rt.handle_overlay_msg(StudioOverlayMsg::SetMode(mode));
                            rt.sync_surfaces();
                        } else {
                            rt.dismiss_active_modals();
                        }
                        self.reset_input();
                    }
                    return true;
                }
                if !modal && matches!(key, Key::Named(NamedKey::F3)) {
                    if pressed && !repeat {
                        let _ = rt.handle_overlay_msg(StudioOverlayMsg::TogglePlayDebug);
                        rt.sync_surfaces();
                    }
                    return true;
                }
                if playing {
                    if let Some(token) = game_key_token(key) {
                        if !pressed {
                            return self.pressed_keys.remove(&token);
                        }
                        let widget = rt.session.live.profile == ProjectProfileKind::UiWidget;
                        if widget && (editing || self.modifiers.control()) {
                            return false;
                        }
                        rt.product_keys_received.push(token.clone());
                        if widget {
                            // Iced receives both edges of any key without an App action.
                            if !rt.try_widget_play_key(&token) {
                                return false;
                            }
                            rt.sync_surfaces();
                        }
                        self.pressed_keys.insert(token);
                        return true;
                    }
                } else if !modal && self.modifiers.control() {
                    if let Key::Character(ch) = key {
                        let command = match ch.to_ascii_lowercase().as_str() {
                            "z" if !editing => Some(StudioOverlayMsg::Undo),
                            "y" if !editing => Some(StudioOverlayMsg::Redo),
                            "s" => self
                                .compositor
                                .as_mut()
                                .and_then(|comp| comp.source_save_shortcut(rt, receiver)),
                            _ => None,
                        };
                        if let Some(command) = command {
                            if pressed && !repeat {
                                if let Err(err) = rt.handle_overlay_msg(command) {
                                    rt.report_surface_error(err.to_string());
                                }
                                rt.sync_surfaces();
                            }
                            return true;
                        }
                    }
                }
            } else if escape {
                if pressed && !repeat {
                    shell.launcher_ui.update(LauncherMsg::CloseModals);
                    self.reset_input();
                }
                return true;
            }
        }
        false
    }
}

impl ApplicationHandler for WindowedStudioApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.schedule.invalidate();
        if self.window.is_some() {
            return;
        }
        let Ok(window) = event_loop.create_window(
            Window::default_attributes()
                .with_visible(!cfg!(test))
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
        if let Some(shell) = self.shell.as_mut() {
            shell.update_logical_size(w, h, scale);
        }
        self.window = Some(window);
        self.target = Some(target);
        self.blit = Some(blit);
        self.compositor = Some(compositor);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        self.schedule.note_event(&event);
        match event {
            WindowEvent::CloseRequested => {
                self.close_shell();
                event_loop.exit();
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.reset_input();
                if let (Some(comp), Some(target), Some(win)) = (
                    self.compositor.as_mut(),
                    self.target.as_mut(),
                    self.window.as_ref(),
                ) {
                    let scale = win.scale_factor() as f32;
                    let size = win.inner_size();
                    let w = size.width.max(1);
                    let h = size.height.max(1);
                    let _ = target.handle_resize(&comp.gpu, w, h);
                    let _ = comp.resize(w, h, scale);
                    if let Some(shell) = self.shell.as_mut() {
                        shell.update_logical_size(w, h, scale);
                    }
                }
            }
            WindowEvent::CursorEntered { .. } => self.cursor_inside = true,
            WindowEvent::CursorLeft { .. } => self.cursor_inside = false,
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_inside = true;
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
                let (dx, dy) = (dx / scale, dy / scale);
                if let Some(start) = self.right_pick_start {
                    if (logical_pt[0] - start[0]).hypot(logical_pt[1] - start[1]) > 4.0 {
                        self.right_pick_start = None;
                        self.right_dragging = true;
                    }
                }
                if let Some(target) = self.active_left_target {
                    self.send_to(
                        target,
                        Event::Mouse(mouse::Event::CursorMoved {
                            position: Point::new(logical_pt[0], logical_pt[1]),
                        }),
                    );
                }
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
                                    let [yaw, pitch] =
                                        forge_runtime::play_camera::orbit_delta(dx, dy, 1.);
                                    w.orbit_camera(yaw, pitch);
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
                self.modifiers = keyboard::Modifiers::default();
                self.reset_input();
                if let Some(rt) = self.shell.as_mut().and_then(|s| s.runtime.as_mut()) {
                    if !rt.modal_open()
                        && rt.session.dispatcher.mode != InteractionMode::Play
                        && rt.overlay_drawn()
                    {
                        rt.release_toolkit();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match button {
                MouseButton::Left => match state {
                    ElementState::Pressed => {
                        let logical_pt = self.logical_cursor();
                        self.right_pick_start = None;
                        self.right_dragging = false;
                        if self.outside_modal(logical_pt) {
                            self.active_left_target = None;
                            return;
                        }
                        let mut started_gizmo = false;
                        if let (Some(comp), Some(shell)) =
                            (self.compositor.as_mut(), self.shell.as_mut())
                        {
                            if let Some(rt) = shell.runtime.as_mut() {
                                if rt.session.dispatcher.mode == InteractionMode::Edit
                                    && !rt.overlay_ui.read_only
                                    && !rt.modal_open()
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
                            self.focus_surface(Some(ActivePointerTarget::ViewportPick));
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
                        self.focus_surface(Some(target));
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
                                    rt.product_ui.gizmo_preview_pos = None;
                                    if g2d.current_pos == g2d.orig_pos {
                                        return;
                                    }
                                    if let Err(error) = rt.commit_2d_gizmo_position(
                                        &g2d.instance_name,
                                        g2d.current_pos,
                                    ) {
                                        rt.report_surface_error(error.to_string());
                                    }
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
                                    // Pressing an axis without moving must not create an undo step.
                                    if g3d.last_delta.iter().all(|n| n.abs() < 1e-4) {
                                        return;
                                    }
                                    if let Err(error) = rt.commit_3d_gizmo_position(
                                        &g3d.instance_name,
                                        g3d.orig_center,
                                        g3d.last_delta,
                                    ) {
                                        rt.report_surface_error(error.to_string());
                                    } else if let Err(error) = comp.sync_view3d(rt) {
                                        rt.report_surface_error(error.to_string());
                                    }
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
                    let pt = self.logical_cursor();
                    match state {
                        ElementState::Pressed => {
                            if self.active_left_target.is_none() && !self.overlay_at(pt) {
                                if let Some(rt) =
                                    self.shell.as_ref().and_then(|s| s.runtime.as_ref())
                                {
                                    if rt.session.dispatcher.mode == InteractionMode::Play {
                                        self.right_dragging =
                                            rt.session.live.profile == ProjectProfileKind::View3d;
                                    } else if !rt.tilemap.active_paint {
                                        self.right_pick_start = Some(pt);
                                    }
                                }
                            }
                        }
                        ElementState::Released => {
                            self.right_dragging = false;
                            if let Some(start) = self.right_pick_start.take() {
                                if !self.overlay_at(pt) {
                                    self.focus_surface(Some(ActivePointerTarget::ViewportPick));
                                    if let (Some(comp), Some(rt)) = (
                                        self.compositor.as_mut(),
                                        self.shell.as_mut().and_then(|s| s.runtime.as_mut()),
                                    ) {
                                        let _ = comp.route_window_right_click(rt, start);
                                    }
                                }
                            }
                        }
                    }
                }
                MouseButton::Middle => {
                    self.middle_dragging =
                        state == ElementState::Pressed && !self.overlay_at(self.logical_cursor());
                }
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let pt = self.logical_cursor();
                if self.outside_modal(pt) {
                    return;
                }
                let scale = self
                    .window
                    .as_ref()
                    .map_or(1.0, |w| w.scale_factor() as f32);
                let delta = logical_scroll(delta, scale);
                let event = Event::Mouse(mouse::Event::WheelScrolled { delta });
                if self.overlay_at(pt) {
                    self.send_to(ActivePointerTarget::StudioOverlay, event);
                } else if let Some(rt) = self.shell.as_mut().and_then(|s| s.runtime.as_mut()) {
                    if rt.session.live.profile != ProjectProfileKind::View3d {
                        self.send_to(ActivePointerTarget::ProductSurface, event);
                        return;
                    }
                    let y = match delta {
                        mouse::ScrollDelta::Lines { y, .. } => y,
                        mouse::ScrollDelta::Pixels { y, .. } => y / 32.0,
                    };
                    if rt.session.dispatcher.mode == InteractionMode::Play {
                        if let Some(w) = rt.play_3d_world.as_mut() {
                            w.zoom_camera(y);
                            rt.play_3d_camera_override = Some((w.camera_eye, w.camera_target));
                        }
                    } else if let Some(v3d) =
                        self.compositor.as_mut().and_then(|c| c.view3d.as_mut())
                    {
                        let _ = v3d.zoom_camera(y);
                    }
                }
            }
            WindowEvent::ModifiersChanged(new_mods) => {
                self.modifiers = iced_winit::conversion::modifiers(new_mods.state());
                self.send_to(
                    self.keyboard_receiver(),
                    Event::Keyboard(keyboard::Event::ModifiersChanged(self.modifiers)),
                );
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.handle_key(&event),
            WindowEvent::Ime(ime) => {
                if let Some(event) = self.ime.convert(ime) {
                    self.send_to(self.keyboard_receiver(), event);
                }
            }
            WindowEvent::RedrawRequested => self.draw_window(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.wait_for_work(event_loop);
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

#[cfg(test)]
mod plan045_toolkit_input {
    use super::*;

    fn with_workspace(source: &str, check: impl FnOnce(&mut StudioCompositor, &mut StudioRuntime)) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        fs::write(dir.path().join("src/main.at"), source).unwrap();
        let mut rt = StudioRuntime::open(dir.path(), 960, 640).unwrap();
        let mut comp = StudioCompositor::new(1200, 800, 1.25).unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert_eq!(rt.overlay_ui.logical_size, [960., 640.]);
        assert!(!rt.overlay_drawn());
        check(&mut comp, &mut rt);
        rt.session.close();
    }

    #[test]
    fn plan044_ctrl_s_requires_the_visible_dirty_editor_to_own_focus() {
        use crate::workbench::WorkbenchTab;
        use ActivePointerTarget::{ProductSurface, StudioOverlay};
        let src = include_str!("../../../fixtures/plan001/counter/src/front/app.at");
        with_workspace(src, |comp, rt| {
            let target = Id::from("source-editor-focus");
            let draft = src.replace("Counter:", "Saved:");
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleWorkbench)
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::SourceEditorChanged(draft.clone()))
                .unwrap();
            assert!(comp.source_save_shortcut(rt, StudioOverlay).is_none());
            comp.studio_surface
                .focus_text_input(&rt.overlay_ui, target.clone());
            assert!(comp.source_save_shortcut(rt, ProductSurface).is_none());
            assert!(comp.source_save_shortcut(rt, StudioOverlay).is_some());
            rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(
                WorkbenchTab::Hierarchy,
            ))
            .unwrap();
            assert!(comp.source_save_shortcut(rt, StudioOverlay).is_none());
            rt.dismiss_active_modals();
            assert!(rt.workbench.editor_dirty);
            assert!(comp.source_save_shortcut(rt, StudioOverlay).is_none());
            let file = rt.session.project.roots.root.join("src/main.at");
            assert_eq!(fs::read_to_string(&file).unwrap(), src);

            rt.handle_overlay_msg(StudioOverlayMsg::SelectWorkbenchTab(WorkbenchTab::Files))
                .unwrap();
            comp.studio_surface.focus_text_input(&rt.overlay_ui, target);
            let command = comp.source_save_shortcut(rt, StudioOverlay).unwrap();
            rt.handle_overlay_msg(command).unwrap();
            assert_eq!(fs::read_to_string(&file).unwrap(), draft);
            assert!(comp.source_save_shortcut(rt, StudioOverlay).is_none());
        });
    }

    #[test]
    fn secondary_click_and_command_shortcuts_ignore_play_and_modal_input() {
        let counter = include_str!("../../../fixtures/plan001/counter/src/front/app.at");
        with_workspace(counter, |comp, rt| {
            let button = crate::product_pick::components(&mut comp.product_surface, rt)
                .into_iter()
                .find(|hit| hit.tag == "button")
                .unwrap();
            let pt = [button.bounds.center_x(), button.bounds.center_y()];
            assert!(matches!(
                comp.route_window_right_click(rt, pt).unwrap(),
                WindowClickOutcome::PickedUi { selected: Some(_) }
            ));
            assert!(!rt.overlay_ui.command_open);
            assert_eq!(rt.component_hit.as_ref().unwrap().member, button.member);
            assert_eq!(rt.product_events_dispatched, 0);
            assert!(rt.overlay_ui.anchor.is_some());

            let blank = [870., 530.];
            assert_eq!(
                comp.route_window_right_click(rt, blank).unwrap(),
                WindowClickOutcome::StudioOverlay
            );
            assert!(rt.overlay_ui.command_open);
            assert!(rt.session.selection.is_none());
            rt.dismiss_active_modals();
            assert!(!rt.overlay_drawn());
            for (key, ctrl) in [("F10", false), ("k", true)] {
                let action = StudioScriptAction::SendKey {
                    key: key.into(),
                    ctrl,
                };
                comp.execute_workspace_script_step(0, &action, rt).unwrap();
                assert!(rt.overlay_ui.command_open);
                comp.execute_workspace_script_step(1, &StudioScriptAction::HostEscape, rt)
                    .unwrap();
                assert!(!rt.overlay_drawn());
            }
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleSettingsModal)
                .unwrap();
            assert!(!rt.handle_toolkit_shortcut("F10", false).unwrap());
            assert!(!rt.overlay_ui.command_open);
            rt.dismiss_active_modals();
            rt.handle_overlay_msg(StudioOverlayMsg::SetMode(InteractionMode::Play))
                .unwrap();
            assert_eq!(
                comp.route_window_right_click(rt, blank).unwrap(),
                WindowClickOutcome::ProductSurface
            );
            assert!(!rt.handle_toolkit_shortcut("K", true).unwrap());
            assert!(!rt.overlay_drawn());
        });
    }

    #[test]
    fn scrolling_a_selected_component_out_of_view_dismisses_its_toolkit() {
        let items = (0..24)
            .map(|i| format!("text \"Row {i}\""))
            .collect::<Vec<_>>()
            .join("\n");
        let source = format!("widget App {{\n    model {{ var count int = 0 }}\n    view {{\n        scrollable {{\n{items}\n        }}\n    }}\n}}\n");
        with_workspace(&source, |comp, rt| {
            let first = crate::product_pick::components(&mut comp.product_surface, rt)
                .into_iter()
                .find(|hit| hit.tag == "text")
                .unwrap();
            let pt = [first.bounds.center_x(), first.bounds.center_y()];
            comp.route_window_left_click(rt, pt, false).unwrap();
            assert!(rt.overlay_ui.anchor.is_some());
            let scroll = Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x: 0., y: -200. },
            });
            comp.render_frame(
                rt,
                &[scroll],
                &[],
                mouse::Cursor::Available(Point::new(pt[0], pt[1])),
            );
            assert!(rt.session.selection.is_none());
            assert!(rt.overlay_ui.anchor.is_none());
            assert!(!rt.overlay_drawn());
        });
    }
}

#[cfg(test)]
mod plan044_window_input {
    use super::*;

    #[test]
    fn named_keys_reach_the_actual_game_input_map() {
        for (key, expected) in [
            (NamedKey::ArrowUp, "ArrowUp"),
            (NamedKey::ArrowDown, "ArrowDown"),
            (NamedKey::ArrowLeft, "ArrowLeft"),
            (NamedKey::ArrowRight, "ArrowRight"),
            (NamedKey::Space, "Space"),
        ] {
            let token = game_key_token(&Key::Named(key)).unwrap();
            assert_eq!(forge_runtime::normalize_key_to_input_code(&token), expected);
        }
        assert_eq!(
            game_key_token(&Key::Character(" ".into())).as_deref(),
            Some("Space")
        );
        assert!(game_key_token(&Key::Named(NamedKey::Escape)).is_none());
    }

    #[test]
    fn focus_and_scroll_are_surface_local() {
        use ActivePointerTarget::{ProductSurface, StudioOverlay};
        let create = Some(InteractionMode::Create);
        assert_eq!(
            keyboard_receiver(create, false, Some(ProductSurface)),
            ProductSurface
        );
        assert_eq!(
            keyboard_receiver(create, false, Some(StudioOverlay)),
            StudioOverlay
        );
        assert_eq!(
            keyboard_receiver(create, true, Some(ProductSurface)),
            StudioOverlay
        );
        assert_eq!(
            keyboard_receiver(Some(InteractionMode::Play), false, Some(StudioOverlay)),
            ProductSurface
        );
        let delta = MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(12.0, -60.0));
        assert_eq!(
            logical_scroll(delta, 1.5),
            mouse::ScrollDelta::Pixels { x: 8.0, y: -40.0 }
        );
    }

    #[test]
    fn ime_commits_once_and_ignores_unfocused_input() {
        use iced_wgpu::core::input_method;
        let mut ime = WindowIme::default();
        assert!(ime.convert(Ime::Commit("旧".into())).is_none());
        ime.allowed = true;
        let preedit = ime.convert(Ime::Preedit("ni".into(), Some((0, 2))));
        assert!(matches!(
            preedit,
            Some(Event::InputMethod(input_method::Event::Preedit(_, _)))
        ));
        assert!(ime.consumes_key(Some("n")));
        let event = ime.convert(Ime::Commit("你".into()));
        assert!(
            matches!(event, Some(Event::InputMethod(input_method::Event::Commit(s))) if s == "你")
        );
        assert!(ime.consumes_key(Some("你")));
        assert!(!ime.consumes_key(Some("你")));
    }
}
