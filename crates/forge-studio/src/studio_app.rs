//! Studio runtime state, Iced SurfaceUIs, and single-receiver interaction routing.

use crate::anim_studio::{sampled_frame_handle, AnimPreviewCanvas, SpriteAnimStudioState};
use crate::authoring::{
    build_changeset_diffs, AuthoringUiState, PendingAiProposal, PendingScopeModal,
};
use crate::canvas2d::{
    decode_png_sprites, fit_product_viewport, hit_test_gizmo_2d, pick_shape_at_logical,
    screen_to_tile_cell, Canvas2dProgram, CanvasParticleDot, Gizmo2dDrag, GizmoAxis,
};
use crate::character_studio::{CharacterStudioState, PaperDollPreviewCanvas};
use crate::editor_highlight::{at_highlight_format, AtSyntaxHighlighter};
use crate::export_modal::ExportModalState;
use crate::file_dialog::{default_file_dialog, FileDialogPort};
use crate::fx_debug_studio::{FxInputStudioState, FxPreviewCanvas, PlayDebugSnapshot};
use crate::gameplay3d_studio::Gameplay3dStudioState;
use crate::jobs::{BackgroundJobKind, BackgroundJobManager, JobEvent};
use crate::rig_studio::{RigEditorCanvas, RigStudioState, RigTool};
use crate::script::{ActionTrace, StudioScriptAction};
use crate::settings::{resolve_studio_home, LauncherSettings};
use crate::theme::{contrast_fg_on, AutoUiBoxStyle, ResolvedThemeTokens, ThemeFamily, ThemeMode};
use crate::tilemap_studio::{TileMapEditorState, TileTool};
use crate::workbench::{WorkbenchTab, WorkbenchUiState};
use agp::audio::AudioEngine;
use agp::host::iced_surface::{IcedSurface, SurfaceElement, SurfaceUi};
use agp::input2d::InputState2D;
use agp::render2d::tileset::{AutoTileMode, TileSetV2};
use forge_agent::{
    AgentOrchestrator, AgentPort, AsyncJobPreparation, CancelToken, JobState, TargetScope,
};
use forge_app::assets::AssetKind;
use forge_app::{
    DispatchAction, ForgeAppError, ForgeAppSession, InteractionMode, ProgressiveCoordinator,
    ProjectMemoryStore, ScopeCoordinator, ScopeTier, SlotAnswer, SlotAnswerOutcome,
    SlotTriggerOutcome,
};
use forge_outputs::OutputBackend;
use forge_project::{EditIntent, EditKind, SourceEntryKind, SourceKey};
use forge_runtime::character_gear::{
    GearSlot, DEFAULT_CHAR_REL, DEFAULT_ITEM_REGISTRY_REL, DEFAULT_PAPERDOLL_ATLAS_REL,
    GEAR_TINT_PALETTE,
};
use forge_runtime::fx_input_audio::{
    binding_summary_list, normalize_key_to_input_code, synthesize_default_event_wav,
    ForgeFxLightingDoc, Fx2dPresetKind, DEFAULT_AUDIO_MAP_REL, DEFAULT_FX_DOC_REL,
    DEFAULT_INPUT_MAP_REL,
};
use forge_runtime::live::{AssetGenerationManager, LiveAcceptOutcome, PreservationAllowlist};
use forge_runtime::rig_skinning::{RigIkSolver, DEFAULT_BAKED_RIG_SHEET_REL, DEFAULT_RIG_REL};
use forge_runtime::sprite_anim2d::{
    FacingDir, SpriteAnimGraph, DEFAULT_ANIM_REL, DEFAULT_GENERATED_SHEET_REL,
};
use forge_runtime::{
    extract_project_theme_directive, load_gameplay2d_doc, load_gameplay3d_doc, AppDataStore,
    Atmosphere3dPreset, ComponentFieldValue, DynamicVisual3d, ForgeGameplay2dDoc, ForgeTileMapDoc,
    Gameplay2dDrawState, Gameplay2dOutcome, Gameplay2dRuntime, Gameplay3dOutcome,
    Gameplay3dRuntime, LanguagePort, MotionMode2d, Play2dWorld, Play3dWorld, ProjectProfileKind,
    TopdownAvSession, VerifiedKind, VerifiedSceneShape, VerifiedWidgetElement, ViewportTransform,
    DEFAULT_APP_DATA_REL, DEFAULT_GAMEPLAY2D_REL, DEFAULT_GAMEPLAY3D_REL,
};
use iced::widget::image::Handle as ImageHandle;
use iced::widget::{
    button, canvas, checkbox, container, image as iced_image, progress_bar, row, scrollable,
    slider, text, text_editor, text_input, themer, toggler, Space,
};
use iced::{Alignment, Background, Border, Color, Element, Length};
use iced_wgpu::core::keyboard;
use iced_wgpu::core::keyboard::key::{Named, NativeCode, Physical};
use iced_wgpu::core::widget::Id;
use iced_wgpu::core::{mouse, Event, Point, SmolStr};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Human-readable mode label shared across reports and UI badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StudioModeLabel;

impl StudioModeLabel {
    pub fn as_str(mode: InteractionMode) -> &'static str {
        match mode {
            InteractionMode::Create => "Create",
            InteractionMode::Edit => "Edit",
            InteractionMode::Play => "Play",
        }
    }
}

mod overlay;
mod product;
mod saved_assets;
pub use overlay::{SourceEditorContent, StudioOverlayMsg, StudioOverlayUi};
pub use product::{ProductMsg, ProductSurfaceUi};

#[allow(dead_code)]
pub(crate) fn dark_input_style(
    _theme: &iced::Theme,
    status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    ResolvedThemeTokens::studio_default().text_input_style(status)
}

#[allow(dead_code)]
pub(crate) fn dark_editor_style(
    _theme: &iced::Theme,
    status: iced::widget::text_editor::Status,
) -> iced::widget::text_editor::Style {
    ResolvedThemeTokens::studio_default().text_editor_style(status)
}

struct DiagnosticFix {
    job_id: Option<String>,
    path: String,
    draft_hash: String,
}

/// Top-level application coordinator backing both windowed and headless Studio execution.
pub struct StudioRuntime {
    pub session: ForgeAppSession,
    pub topdown: Option<TopdownAvSession>,
    pub asset_generations: AssetGenerationManager,
    pub product_ui: ProductSurfaceUi,
    pub overlay_ui: StudioOverlayUi,
    pub orchestrator: AgentOrchestrator,
    pub progressive: ProgressiveCoordinator,
    pub memory_store: Option<ProjectMemoryStore>,
    pub settings: LauncherSettings,
    pub provider_override: Option<Arc<dyn AgentPort>>,
    pub file_dialog: Arc<dyn FileDialogPort>,
    pub last_selected_key: Option<SourceKey>,
    pub component_hit: Option<crate::product_pick::ComponentHit>,
    pub product_keys_received: Vec<String>,
    pub authoring: AuthoringUiState,
    pending_scope_revision: Option<forge_project::ProjectRevision>,
    diagnostic_fix: Option<DiagnosticFix>,
    pub workbench: WorkbenchUiState,
    pub export_modal: ExportModalState,
    pub tilemap: TileMapEditorState,
    pub anim_studio: SpriteAnimStudioState,
    pub char_studio: CharacterStudioState,
    pub rig_studio: RigStudioState,
    pub fx_studio: FxInputStudioState,
    pub gameplay3d_studio: Gameplay3dStudioState,
    pub app_data: AppDataStore,
    app_checkpoint: forge_runtime::app_data::AppDataCheckpoint,
    pub input_state: InputState2D,
    pub input_held_codes: BTreeSet<String>,
    pub play_debug: PlayDebugSnapshot,
    pub play_2d_world: Option<Play2dWorld>,
    pub play_3d_world: Option<Play3dWorld>,
    pub play_gameplay_3d: Option<Gameplay3dRuntime>,
    pub play_3d_atmosphere: Option<Atmosphere3dPreset>,
    pub play_3d_beacon_light: Option<([f32; 3], [f32; 3], f32)>,
    pub play_3d_dynamic_visuals: Vec<DynamicVisual3d>,
    pub play_3d_camera_override: Option<([f32; 3], [f32; 3])>,
    pub play_anim_graph: Option<SpriteAnimGraph>,
    pub play_actor_frame: Option<ImageHandle>,
    pub play_hud_summary: Option<String>,
    pub gameplay_doc: Option<ForgeGameplay2dDoc>,
    pub play_gameplay: Option<Gameplay2dRuntime>,
    pub pre_play_viewport: Option<ViewportTransform>,
    pub jobs: BackgroundJobManager,
    pub audio: AudioEngine,
    pub product_events_dispatched: usize,
    pub selected_node: Option<String>,
    pub width: u32,
    pub height: u32,
}

impl StudioRuntime {
    pub fn open(project_root: &Path, width: u32, height: u32) -> Result<Self, ForgeAppError> {
        let home = resolve_studio_home(None);
        Self::open_with_options(
            project_root,
            width,
            height,
            LauncherSettings::default_for_home(&home),
            None,
        )
    }

    pub fn open_with_options(
        project_root: &Path,
        width: u32,
        height: u32,
        settings: LauncherSettings,
        provider_override: Option<Arc<dyn AgentPort>>,
    ) -> Result<Self, ForgeAppError> {
        let mut session = ForgeAppSession::open(project_root)?;
        session.viewport.width = width as f32;
        session.viewport.height = height as f32;
        if session.live.profile == ProjectProfileKind::Scene2D {
            if let Ok(obs) = session.live.observe() {
                session.viewport = fit_product_viewport(&session, &obs.scene_shapes, width, height);
            }
        }

        let mut allowlist = PreservationAllowlist::default_app_and_game();
        allowlist
            .allowed_fields
            .extend(["count".to_string(), "score".to_string()]);
        let _ = session.enable_live_editing(allowlist, false);

        let memory_path = project_root.join(forge_app::progressive::MEMORY_REL_PATH);
        let memory_store = if memory_path.exists() {
            ProjectMemoryStore::open(&session.project).ok()
        } else {
            None
        };

        let asset_generations = AssetGenerationManager::new(&session.project.revision.project_id);
        let mut audio = AudioEngine::new_default();
        for (rel, bytes) in &session.project.asset_files {
            let lower = rel.to_ascii_lowercase();
            if lower.ends_with(".wav") || lower.ends_with(".ogg") {
                let _ = audio.load_bytes(rel, bytes.clone());
            }
        }

        let tilemap = TileMapEditorState::load_for_project(project_root);
        let anim_studio =
            SpriteAnimStudioState::load_for_project(project_root, &session.project.asset_files);
        let char_studio = CharacterStudioState::load_for_project(project_root);
        let rig_studio = RigStudioState::load_for_project(project_root);
        let fx_studio = FxInputStudioState::load_for_project(project_root);
        let gameplay3d_studio = Gameplay3dStudioState::load_for_project(project_root);
        let play_3d_atmosphere = (session.live.profile == ProjectProfileKind::View3d
            && gameplay3d_studio.has_persisted_doc)
            .then_some(gameplay3d_studio.doc.atmosphere);
        let data_path = project_root.join(DEFAULT_APP_DATA_REL);
        let (app_data, app_checkpoint) = if session.live.profile == ProjectProfileKind::UiWidget {
            forge_runtime::app_data::AppDataCheckpoint::load_for_app(&data_path, None)
                .map_err(ForgeAppError::AssetWorkbench)?
        } else {
            forge_runtime::app_data::AppDataCheckpoint::load(&data_path)
        };
        let gameplay_doc = (session.live.profile == ProjectProfileKind::Scene2D)
            .then(|| load_gameplay2d_doc(project_root))
            .flatten();
        let input_state = InputState2D::new(fx_studio.input_doc.clone());
        let mut rt = Self {
            session,
            topdown: None,
            asset_generations,
            product_ui: ProductSurfaceUi::default(),
            overlay_ui: StudioOverlayUi::default(),
            orchestrator: AgentOrchestrator::default(),
            progressive: ProgressiveCoordinator::new(),
            memory_store,
            settings,
            provider_override,
            file_dialog: default_file_dialog(),
            last_selected_key: None,
            component_hit: None,
            product_keys_received: Vec::new(),
            authoring: AuthoringUiState::default(),
            pending_scope_revision: None,
            diagnostic_fix: None,
            workbench: WorkbenchUiState::default(),
            export_modal: ExportModalState::default(),
            tilemap,
            anim_studio,
            char_studio,
            rig_studio,
            fx_studio,
            gameplay3d_studio,
            app_data,
            app_checkpoint,
            input_state,
            input_held_codes: BTreeSet::new(),
            play_debug: PlayDebugSnapshot::default(),
            play_2d_world: None,
            play_3d_world: None,
            play_gameplay_3d: None,
            play_3d_atmosphere,
            play_3d_beacon_light: None,
            play_3d_dynamic_visuals: Vec::new(),
            play_3d_camera_override: None,
            play_anim_graph: None,
            play_actor_frame: None,
            play_hud_summary: None,
            gameplay_doc,
            play_gameplay: None,
            pre_play_viewport: None,
            jobs: BackgroundJobManager::new(),
            audio,
            product_events_dispatched: 0,
            selected_node: None,
            width,
            height,
        };
        rt.sync_surfaces();
        Ok(rt)
    }

    pub(crate) fn try_widget_play_key(&mut self, key: &str) -> bool {
        if !dispatch_play_key(&mut self.session, key) {
            return false;
        }
        self.product_events_dispatched += 1;
        true
    }

    pub fn handle_play_key(&mut self, key: &str) {
        if self.session.live.profile == ProjectProfileKind::UiWidget {
            self.try_widget_play_key(key);
            return;
        }
        // A scripted SendKey is one tap. Advance the same world that the
        // window and StepPlay render, then release without a second tick.
        let dt = if self.session.live.profile == ProjectProfileKind::Scene2D {
            forge_runtime::FIXED_PLAY_DT
        } else {
            forge_runtime::FIXED_PLAY3D_DT
        };
        let token = match key.to_ascii_lowercase().as_str() {
            "arrowup" => "ArrowUp",
            "arrowdown" => "ArrowDown",
            "arrowleft" => "ArrowLeft",
            "arrowright" => "ArrowRight",
            " " => "Space",
            _ => key,
        };
        self.step_play_frame(dt, &BTreeSet::from([token.to_owned()]));
        for code in &self.input_held_codes {
            self.input_state.set_key(code, false);
        }
        self.input_held_codes.clear();
        self.input_state.step(0.0);
        self.product_events_dispatched += 1;
    }

    pub(crate) fn report_surface_error(&mut self, message: String) {
        eprintln!("Studio: {message}");
        self.overlay_ui.surface_error = Some(message);
    }

    pub fn tick_app_timers(&mut self, dt: f32) -> Vec<String> {
        let (finished, due) = self.app_checkpoint.tick(&mut self.app_data, dt);
        if due {
            if let Err(err) = self.flush_app_timers() {
                self.report_surface_error(format!("App timer checkpoint failed: {err}"));
            }
        }
        if !finished.is_empty() {
            self.trigger_audio_event("victory");
            self.product_ui.app_data.kv.clone_from(&self.app_data.kv);
        }
        if !finished.is_empty() || self.app_data.has_running_timers() {
            self.product_ui
                .app_data
                .timers
                .clone_from(&self.app_data.timers);
        }
        finished
    }

    pub fn flush_app_timers(&mut self) -> Result<(), String> {
        self.app_checkpoint.flush(&self.app_data)
    }

    fn save_app_changes(&mut self) -> Result<(), ForgeAppError> {
        self.app_checkpoint
            .save_changes(&self.app_data)
            .map_err(ForgeAppError::AssetWorkbench)
    }

    pub fn set_provider_override(&mut self, provider: Arc<dyn AgentPort>) {
        self.provider_override = Some(provider);
    }

    pub fn set_file_dialog_port(&mut self, port: Arc<dyn FileDialogPort>) {
        self.file_dialog = port;
    }

    pub fn select_hierarchy_node(&mut self, idx: usize) {
        let Some(node) = self.workbench.hierarchy_nodes.get(idx).cloned() else {
            return;
        };
        self.workbench.selected_hierarchy_idx = Some(idx);
        self.component_hit = None;
        let key = node.source_key.or_else(|| {
            if self.session.live.profile == ProjectProfileKind::UiWidget {
                return None;
            }
            self.session
                .project
                .source_index
                .entries
                .iter()
                .find(|e| {
                    e.key.instance_path.last().map(String::as_str)
                        == Some(node.instance_name.as_str())
                        || e.key.decl == node.instance_name
                })
                .map(|e| e.key.clone())
        });
        let reason = match key
            .as_ref()
            .and_then(|key| self.session.project.source_index.get(key))
        {
            None => Some("No stable source binding".to_string()),
            Some(entry) => entry.readonly_reason.clone(),
        };
        let sel = forge_runtime::Selection {
            project_id: self.session.project.revision.project_id.clone(),
            revision_seq: self.session.project.revision.seq,
            session_id: self.session.live.session_id,
            frame_seq: self.session.live.frame_seq,
            instance_path: vec![node.instance_name.clone()],
            source_key: key.clone(),
            is_readonly: reason.is_some(),
            readonly_reason: reason,
        };
        self.session.inspector = Some(self.session.build_inspector(&sel));
        self.session.selection = Some(sel);
        self.last_selected_key = key;
        self.authoring.force_refresh_inspector_drafts(&self.session);
    }

    pub fn set_audio_engine_for_test(&mut self, mut engine: AudioEngine) {
        for (rel, bytes) in &self.session.project.asset_files {
            let lower = rel.to_ascii_lowercase();
            if lower.ends_with(".wav") || lower.ends_with(".ogg") {
                let _ = engine.load_bytes(rel, bytes.clone());
            }
        }
        self.audio = engine;
    }

    pub fn audition_audio_asset(&mut self, rel_path: &str) -> Result<(), String> {
        let bytes = self
            .session
            .project
            .asset_files
            .get(rel_path)
            .cloned()
            .ok_or_else(|| format!("missing audio asset `{rel_path}`"))?;
        self.audio.load_bytes(rel_path, bytes)?;
        self.audio.play_sfx(rel_path, 0.85, 1.0)?;
        self.workbench.asset_error = None;
        self.workbench.asset_status = format!("Playing audio `{rel_path}`");
        Ok(())
    }

    pub fn refit_2d_viewport(&mut self) {
        if self.session.live.profile == ProjectProfileKind::Scene2D {
            if let Ok(obs) = self.session.live.observe() {
                self.session.viewport =
                    fit_product_viewport(&self.session, &obs.scene_shapes, self.width, self.height);
            }
        } else {
            self.session.viewport.width = self.width as f32;
            self.session.viewport.height = self.height as f32;
        }
    }

    /// Active selected instance name (`lantern_a`, `beacon`, etc.) for 2D/3D highlight sync.
    pub fn selected_instance_name(&self) -> Option<&str> {
        self.session.selection.as_ref().and_then(|s| {
            s.instance_path.last().map(String::as_str).or_else(|| {
                s.source_key
                    .as_ref()
                    .and_then(|k| k.instance_path.last().map(String::as_str))
            })
        })
    }

    pub fn dismiss_active_modals(&mut self) {
        self.overlay_ui.surface_error = None;
        self.clear_selection();
        self.overlay_ui.command_open = false;
        self.overlay_ui.ai_open = false;
        self.workbench.open = false;
        self.tilemap.active_paint = false;
        if self.session.dispatcher.mode == InteractionMode::Edit {
            self.session.set_mode(InteractionMode::Create);
        }
        self.session.reject_preview();
        self.session.pending_reset = None;
        self.authoring.scope_modal = None;
        self.export_modal.open = false;
        self.overlay_ui.settings_open = false;
        self.overlay_ui.studios_menu_open = false;
        self.tilemap.tileset_modal_open = false;
        self.anim_studio.modal_open = false;
        self.char_studio.foundry_open = false;
        self.char_studio.wardrobe_open = false;
        self.rig_studio.modal_open = false;
        self.fx_studio.fx_modal_open = false;
        self.fx_studio.input_modal_open = false;
        self.gameplay3d_studio.modal_open = false;
        self.workbench.rename_preview = None;
        self.sync_surfaces();
    }

    pub fn paint_tile_at_logical(&mut self, logical_pt: [f32; 2]) -> [i32; 2] {
        let [cx, cy] = screen_to_tile_cell(
            &self.session.viewport,
            logical_pt,
            self.tilemap.tilemap.tile_size,
        );
        self.tilemap.apply_at(cx, cy);
        self.sync_surfaces();
        [cx, cy]
    }

    pub fn step_play_frame(&mut self, dt: f32, pressed_keys: &BTreeSet<String>) {
        if self.session.dispatcher.mode != InteractionMode::Play {
            return;
        }
        if self.session.live.profile == ProjectProfileKind::View3d {
            self.step_play_3d_frame(dt, pressed_keys);
            return;
        }
        if self.session.live.profile != ProjectProfileKind::Scene2D {
            return;
        }
        if self.play_2d_world.is_none() {
            self.ensure_play_2d_world();
        }
        if self.play_anim_graph.is_none() {
            self.play_anim_graph = Some(self.anim_studio.doc.to_graph());
        }
        let r_code = normalize_key_to_input_code("r");
        let r_now = pressed_keys
            .iter()
            .any(|k| k.eq_ignore_ascii_case("r") || k.eq_ignore_ascii_case("keyr"));
        let r_just_pressed = r_now && !self.input_held_codes.contains(&r_code);

        let mut new_codes = BTreeSet::new();
        for raw in pressed_keys {
            let code = normalize_key_to_input_code(raw);
            if !code.is_empty() {
                new_codes.insert(code);
            }
        }
        for old in self.input_held_codes.difference(&new_codes) {
            self.input_state.set_key(old, false);
        }
        for cur in &new_codes {
            self.input_state.set_key(cur, true);
        }
        self.input_held_codes = new_codes;
        self.input_state.step(dt);

        if r_just_pressed && self.play_gameplay.is_some() {
            if let Some(gp) = self.play_gameplay.as_mut() {
                gp.reset();
                self.play_hud_summary = Some(gp.hud_summary());
            }
            self.ensure_play_2d_world();
            self.sync_surfaces();
            return;
        }
        let gameplay_active = self
            .play_gameplay
            .as_ref()
            .map(|g| g.outcome == Gameplay2dOutcome::Playing)
            .unwrap_or(true);

        let mv = self
            .input_state
            .get_vector("move_left", "move_right", "move_up", "move_down");
        let ix = mv[0];
        let iy = -mv[1];
        let jump =
            self.input_state.is_action_pressed("jump") || self.input_state.is_buffered("jump");
        if self.input_state.is_action_just_pressed("jump") {
            let _ = self.input_state.consume_buffered("jump");
            self.trigger_audio_event("jump");
        }
        if self.input_state.is_action_just_pressed("interact") {
            self.trigger_audio_event("interact");
        }
        if self.fx_studio.has_persisted_fx {
            self.fx_studio.step_preview(dt);
        }
        let moving = ix.abs() > 0.01 || iy.abs() > 0.01;
        let mut anim_tag = String::new();
        let mut clip_name = "idle".to_string();
        let mut facing_name = "Down".to_string();
        if self.rig_studio.has_persisted_rig {
            if moving {
                self.rig_studio.clip_time += dt;
                clip_name = "rig_walk".to_string();
            } else {
                self.rig_studio.clip_time = 0.0;
                clip_name = "rig_idle".to_string();
            }
            facing_name = if ix < -0.05 { "Left" } else { "Right" }.to_string();
            self.rig_studio.doc.apply_pose_at(self.rig_studio.clip_time);
            let flip_x = ix < -0.05;
            self.play_actor_frame = Some(self.rig_studio.composite_handle(flip_x));
            anim_tag = format!(
                " | Rig {} Keys:{} IK:{}",
                self.rig_studio.doc.skeleton.id,
                self.rig_studio.doc.keyframes.len(),
                self.rig_studio.doc.ik_solver.label()
            );
        } else if self.char_studio.has_persisted_character {
            if let Some(dir) = FacingDir::from_delta(ix, -iy, false) {
                self.char_studio.preview_facing = dir;
            }
            facing_name = format!("{:?}", self.char_studio.preview_facing);
            let steps = self
                .play_2d_world
                .as_ref()
                .map(|w| w.steps_total)
                .unwrap_or(0);
            let frame_idx = if moving {
                clip_name = "walk".to_string();
                ((steps / 8) % 4) as usize
            } else {
                clip_name = "idle".to_string();
                0
            };
            self.char_studio.preview_frame = frame_idx;
            self.play_actor_frame = Some(
                self.char_studio
                    .composite_handle(frame_idx, self.char_studio.preview_facing),
            );
            let st = self.char_studio.total_stats();
            anim_tag = format!(
                " | Char {} ATK:{} DEF:{}",
                self.char_studio.char_doc.appearance.name, st.atk, st.def
            );
        } else if let Some(graph) = self.play_anim_graph.as_mut() {
            if let Some(dir) = FacingDir::from_delta(ix, -iy, false) {
                graph.facing = dir;
            }
            if moving {
                graph.set_state("walk", None);
            } else {
                graph.set_state("idle", None);
            }
            let _events = graph.step(dt);
            if let Some(sample) = graph.sample() {
                clip_name = sample.state.clone();
                facing_name = format!("{:?}", graph.facing);
                anim_tag = format!(" | Anim {}#{}", sample.state, sample.frame_index + 1);
            }
            self.play_actor_frame = sampled_frame_handle(&self.anim_studio.sheet_rgba, graph);
        }
        let mut audio_cue = false;
        let mut pickup_cue = false;
        let mut damage_cue = false;
        let mut victory_cue = false;
        if let Some(world) = self.play_2d_world.as_mut() {
            let mut stepped_ok = false;
            let mut pos_now = world.player_pos;
            let mut state_tag = if !gameplay_active { "DONE" } else { "IDLE" };
            if gameplay_active {
                if let Ok(step) = world.step_fixed(dt, [ix, iy], jump, 160.0) {
                    stepped_ok = true;
                    audio_cue = step.hit_wall_just_now;
                    pos_now = step.pos;
                    state_tag = if step.on_wall {
                        "WALL"
                    } else if step.on_floor {
                        "FLOOR"
                    } else {
                        "MOVE"
                    };
                }
            } else {
                stepped_ok = true;
            }
            if stepped_ok {
                let mut hud_line = format!(
                    "PLAY 60Hz | Pos ({:.0}, {:.0}) | {} | Steps {} | Hits {}{}",
                    pos_now[0],
                    pos_now[1],
                    state_tag,
                    world.steps_total,
                    world.wall_hit_count,
                    anim_tag
                );
                if let Some(gp) = self.play_gameplay.as_mut() {
                    let gp_ev = gp.step(dt, pos_now);
                    if !gp_ev.picked_up.is_empty() {
                        pickup_cue = true;
                    }
                    if gp_ev.damaged {
                        damage_cue = true;
                    }
                    if gp_ev.won {
                        victory_cue = true;
                    }
                    hud_line = format!("{} | {}", gp.hud_summary(), hud_line);
                    if gp.doc.camera_follow {
                        let alpha = (gp.doc.camera_smooth * dt).clamp(0.05, 1.0);
                        self.session.viewport.pan_x +=
                            (pos_now[0] - self.session.viewport.pan_x) * alpha;
                        self.session.viewport.pan_y +=
                            (pos_now[1] - self.session.viewport.pan_y) * alpha;
                    }
                }
                self.play_hud_summary = Some(hud_line);
                let ts = world.tile_size.max(8.0);
                let mut boxes = vec![[pos_now[0], pos_now[1], 24.0, 24.0]];
                for (li, layer) in self.tilemap.tilemap.layers.iter().enumerate() {
                    if !layer.visible {
                        continue;
                    }
                    for k in layer.cells.keys() {
                        if boxes.len() >= 64 {
                            break;
                        }
                        if let Some((cx, cy)) = forge_runtime::parse_cell_key(k) {
                            if self
                                .tilemap
                                .tilemap
                                .is_cell_solid(&self.tilemap.tileset, li, cx, cy)
                            {
                                boxes.push([
                                    (cx as f32 + 0.5) * ts,
                                    (cy as f32 + 0.5) * ts,
                                    ts,
                                    ts,
                                ]);
                            }
                        }
                    }
                }
                self.play_debug.fps = (1.0 / dt.max(0.001)).clamp(1.0, 240.0);
                self.play_debug.frame_ms = dt * 1000.0;
                self.play_debug.step_count = world.steps_total;
                self.play_debug.world_pos = pos_now;
                self.play_debug.velocity = world.velocity;
                self.play_debug.move_vec = [ix, iy];
                self.play_debug.grounded = world.on_floor;
                self.play_debug.anim_clip = clip_name;
                self.play_debug.facing = facing_name;
                self.play_debug.active_particles = self
                    .fx_studio
                    .emitter
                    .as_ref()
                    .map(|e| e.active_count())
                    .unwrap_or(0);
                self.play_debug.time_of_day = self.fx_studio.fx_doc.time_of_day;
                self.play_debug.ambient_rgb = self.fx_studio.fx_doc.day_night_sample().ambient;
                self.play_debug.collider_boxes = boxes;
            }
        }
        if audio_cue || damage_cue {
            self.trigger_audio_event("hit");
        }
        if pickup_cue {
            self.trigger_audio_event("pickup");
        }
        if victory_cue {
            self.trigger_audio_event("victory");
        }
        self.sync_surfaces();
    }

    pub fn trigger_audio_event(&mut self, event: &str) {
        self.play_debug.push_event(format!("sfx:{event}"));
        if self.fx_studio.audio_doc.master_muted {
            return;
        }
        if let Some(binding) = self.fx_studio.audio_doc.find_event(event).cloned() {
            if !self.audio.has_sound(&binding.asset_rel) {
                let bytes = synthesize_default_event_wav(event);
                let _ = self.audio.load_bytes(&binding.asset_rel, bytes);
            }
            let _ = self
                .audio
                .play_sfx(&binding.asset_rel, binding.volume, binding.pitch);
        }
    }

    fn compose_3d_play_visuals(
        world: &Play3dWorld,
        gameplay: Option<&Gameplay3dRuntime>,
    ) -> Vec<DynamicVisual3d> {
        let mut visuals = world.hero_visuals();
        if let Some(gp) = gameplay {
            visuals.extend(gp.dynamic_visuals());
        }
        visuals
    }

    pub fn ensure_play_3d_world(&mut self) {
        if self.session.live.profile != ProjectProfileKind::View3d {
            return;
        }
        let disk_doc = load_gameplay3d_doc(&self.session.project.roots.root);
        let active_doc = if self.gameplay3d_studio.has_persisted_doc {
            Some(self.gameplay3d_studio.doc.clone())
        } else {
            disk_doc
        };
        if let Some(doc) = active_doc {
            self.gameplay3d_studio.doc = doc.clone();
            self.gameplay3d_studio.has_persisted_doc = true;
            self.play_3d_atmosphere = Some(doc.atmosphere);
            self.play_gameplay_3d = Some(Gameplay3dRuntime::from_doc(doc));
        } else {
            self.play_gameplay_3d = None;
            self.play_3d_beacon_light = None;
        }

        if let Ok(verified) = LanguagePort::verify_project(&self.session.project.source_files) {
            if let VerifiedKind::View3d { observed, .. } = verified.kind {
                let mut world = Play3dWorld::from_observed_scene(&observed);
                if let Some(gp) = self.play_gameplay_3d.as_ref() {
                    world.set_spawn(gp.doc.spawn_pos);
                    self.play_3d_dynamic_visuals = Self::compose_3d_play_visuals(&world, Some(gp));
                    self.play_3d_beacon_light = gp.dynamic_beacon_light();
                    self.play_hud_summary = Some(gp.hud_summary());
                    self.product_ui.play_3d_banner = None;
                } else {
                    self.play_3d_dynamic_visuals = world.hero_visuals();
                    self.play_hud_summary = Some(format!(
                        "PLAY 3D 60Hz | Pos ({:.1}, {:.1}, {:.1}) | {} | WASD Move · Space Jump · RMB Orbit · Esc Exit",
                        world.pos[0],
                        world.pos[1],
                        world.pos[2],
                        if world.grounded { "GROUND" } else { "AIR" }
                    ));
                    self.product_ui.play_3d_banner = None;
                }
                self.play_3d_camera_override = Some((world.camera_eye, world.camera_target));
                self.play_3d_world = Some(world);
            }
        }
    }

    fn step_play_3d_frame(&mut self, dt: f32, pressed_keys: &BTreeSet<String>) {
        if self.play_3d_world.is_none() {
            self.ensure_play_3d_world();
        }
        let r_code = normalize_key_to_input_code("r");
        let r_now = pressed_keys
            .iter()
            .any(|k| k.eq_ignore_ascii_case("r") || k.eq_ignore_ascii_case("keyr"));
        let r_just_pressed = r_now && !self.input_held_codes.contains(&r_code);

        let mut new_codes = BTreeSet::new();
        for raw in pressed_keys {
            let code = normalize_key_to_input_code(raw);
            if !code.is_empty() {
                new_codes.insert(code);
            }
        }
        for old in self.input_held_codes.difference(&new_codes) {
            self.input_state.set_key(old, false);
        }
        for cur in &new_codes {
            self.input_state.set_key(cur, true);
        }
        self.input_held_codes = new_codes;
        self.input_state.step(dt);

        if r_just_pressed {
            if let Some(w) = self.play_3d_world.as_mut() {
                if let Some(gp) = self.play_gameplay_3d.as_mut() {
                    gp.reset();
                    w.reset();
                    self.play_3d_dynamic_visuals = Self::compose_3d_play_visuals(w, Some(gp));
                    self.play_3d_beacon_light = gp.dynamic_beacon_light();
                    self.play_hud_summary = Some(gp.hud_summary());
                    self.product_ui.play_3d_banner = None;
                } else {
                    w.reset();
                    self.play_3d_dynamic_visuals = w.hero_visuals();
                    self.play_3d_beacon_light = None;
                    self.play_hud_summary = Some(format!(
                        "PLAY 3D 60Hz | Pos ({:.1}, {:.1}, {:.1}) | Reset | WASD Move · Space Jump · Esc Exit",
                        w.pos[0], w.pos[1], w.pos[2]
                    ));
                }
                self.play_3d_camera_override = Some((w.camera_eye, w.camera_target));
            }
            self.sync_surfaces();
            return;
        }

        let mv = self
            .input_state
            .get_vector("move_left", "move_right", "move_up", "move_down");
        let jump =
            self.input_state.is_action_pressed("jump") || self.input_state.is_buffered("jump");
        if self.input_state.is_action_just_pressed("jump") {
            let _ = self.input_state.consume_buffered("jump");
        }

        let mut jumped = false;
        let mut hit_cue = false;
        let mut pickup_cue = false;
        let mut victory_cue = false;
        if let Some(w) = self.play_3d_world.as_mut() {
            let (res, ev) = w.step_fixed_with_gameplay(
                dt,
                [mv[0], -mv[1]],
                jump,
                self.play_gameplay_3d.as_mut(),
            );
            jumped = res.jumped_just_now;
            hit_cue = res.hit_wall_just_now || res.respawned_just_now;
            let (pos_now, grounded_now, yaw_now) = (res.pos, res.grounded, res.facing_yaw);
            let vel_now = if self
                .play_gameplay_3d
                .as_ref()
                .is_some_and(|g| g.outcome != Gameplay3dOutcome::Playing)
            {
                [0.0; 3]
            } else {
                res.velocity
            };

            if let Some(gp) = self.play_gameplay_3d.as_mut() {
                pickup_cue = !ev.picked_up.is_empty();
                hit_cue |= ev.damaged;
                victory_cue = ev.won || ev.checkpoint_activated.is_some();
                self.play_3d_dynamic_visuals = Self::compose_3d_play_visuals(w, Some(gp));
                self.play_3d_beacon_light = gp.dynamic_beacon_light();
                self.play_hud_summary = Some(gp.hud_summary());
                self.product_ui.play_3d_banner = gp
                    .outcome_banner()
                    .map(|msg| (msg, gp.outcome == Gameplay3dOutcome::Victory));
            } else {
                self.play_3d_dynamic_visuals = w.hero_visuals();
                self.play_3d_beacon_light = None;
                self.product_ui.play_3d_banner = None;
                self.play_hud_summary = Some(format!(
                    "PLAY 3D 60Hz | Pos ({:.1}, {:.1}, {:.1}) | {} | Steps {} | WASD Move · Space Jump · Esc Exit",
                    pos_now[0],
                    pos_now[1],
                    pos_now[2],
                    if grounded_now { "GROUND" } else { "AIR" },
                    w.steps_total
                ));
            }
            self.play_3d_camera_override = Some((w.camera_eye, w.camera_target));
            self.play_debug.fps = (1.0 / dt.max(0.001)).clamp(1.0, 240.0);
            self.play_debug.frame_ms = dt * 1000.0;
            self.play_debug.step_count = w.steps_total;
            self.play_debug.world_pos = [pos_now[0], pos_now[2]];
            self.play_debug.velocity = [vel_now[0], vel_now[2]];
            self.play_debug.move_vec = [mv[0], -mv[1]];
            self.play_debug.grounded = grounded_now;
            self.play_debug.anim_clip = if mv[0].abs() > 0.01 || mv[1].abs() > 0.01 {
                "run3d".into()
            } else {
                "idle3d".into()
            };
            self.play_debug.facing = format!("{:.0}°", yaw_now.to_degrees());
            self.play_debug.collider_boxes = w
                .colliders
                .iter()
                .take(64)
                .map(|c| {
                    [
                        (c.min[0] + c.max[0]) * 0.5,
                        (c.min[2] + c.max[2]) * 0.5,
                        c.max[0] - c.min[0],
                        c.max[2] - c.min[2],
                    ]
                })
                .collect();
        }
        if jumped {
            self.trigger_audio_event("jump");
        }
        if pickup_cue {
            self.trigger_audio_event("pickup");
        }
        if hit_cue {
            self.trigger_audio_event("hit");
        }
        if victory_cue {
            self.trigger_audio_event("victory");
        }
        self.sync_surfaces();
    }

    fn ensure_play_2d_world(&mut self) {
        let start = self
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| {
                let lower = s.instance_name.to_ascii_lowercase();
                lower == "scout" || lower == "player" || lower == "hero"
            })
            .or_else(|| {
                self.product_ui.scene_shapes.iter().find(|s| {
                    !s.instance_name.contains("ground") && !s.instance_name.contains("floor")
                })
            })
            .or_else(|| self.product_ui.scene_shapes.first());
        let (start_pos, half_ext) = match start {
            Some(s) => ([s.x, s.y], [s.width * 0.45, s.height * 0.45]),
            None => ([16.0, 16.0], [10.0, 10.0]),
        };
        self.play_2d_world = Play2dWorld::from_tilemap(
            &self.tilemap.tilemap,
            &self.tilemap.tileset,
            start_pos,
            half_ext,
            self.tilemap.motion_mode,
        )
        .ok();
    }

    pub(crate) fn pick_2d_canvas_at(&mut self, logical_pt: [f32; 2]) -> Option<String> {
        let hit_name = pick_shape_at_logical(
            &self.product_ui.scene_shapes,
            &self.session.viewport,
            logical_pt,
        )
        .map(|s| s.instance_name.clone());

        let Some(instance_name) = hit_name else {
            self.session.selection = None;
            self.session.inspector = None;
            self.last_selected_key = None;
            self.sync_surfaces();
            return None;
        };

        let _ = self.session.click_at(logical_pt, true);
        self.last_selected_key = self
            .session
            .selection
            .as_ref()
            .and_then(|s| s.source_key.clone());
        let matched = self.selected_instance_name() == Some(instance_name.as_str());
        if !matched {
            let source_key = self
                .session
                .project
                .source_index
                .entries
                .iter()
                .find(|e| {
                    e.key.instance_path.last().map(String::as_str) == Some(instance_name.as_str())
                        || e.key.decl == instance_name
                })
                .map(|e| e.key.clone());
            let sel = forge_runtime::Selection {
                project_id: self.session.project.revision.project_id.clone(),
                revision_seq: self.session.project.revision.seq,
                session_id: self.session.live.session_id,
                frame_seq: self.session.live.frame_seq,
                instance_path: vec![instance_name.clone()],
                source_key: source_key.clone(),
                is_readonly: false,
                readonly_reason: None,
            };
            self.session.inspector = Some(self.session.build_inspector(&sel));
            self.session.selection = Some(sel);
            self.last_selected_key = source_key;
        }
        self.sync_surfaces();
        Some(instance_name)
    }

    pub fn begin_2d_gizmo_drag(&self, logical_pt: [f32; 2]) -> Option<Gizmo2dDrag> {
        if self.session.dispatcher.mode != InteractionMode::Edit
            || self.session.live.profile != ProjectProfileKind::Scene2D
        {
            return None;
        }
        let sel = self.product_ui.selected_instance.as_deref()?;
        let bounds = iced::Size::new(
            self.session.viewport.width.max(1.0),
            self.session.viewport.height.max(1.0),
        );
        let axis = hit_test_gizmo_2d(
            &self.product_ui.scene_shapes,
            Some(sel),
            &self.session.viewport,
            bounds,
            logical_pt,
        )?;
        let shape = self
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| s.instance_name == sel)?;
        Some(Gizmo2dDrag {
            instance_name: sel.to_string(),
            axis,
            start_world: self.session.viewport.screen_to_world_2d(logical_pt),
            orig_pos: [shape.x, shape.y],
            current_pos: [shape.x, shape.y],
        })
    }

    fn find_scene_position_attr(&self, instance_name: &str) -> Option<(SourceKey, String)> {
        self.session
            .project
            .source_index
            .entries
            .iter()
            .find_map(|e| {
                let matches_inst =
                    e.key.instance_path.last().map(String::as_str) == Some(instance_name);
                if matches_inst {
                    if let SourceEntryKind::SceneAttr { key, value_text } = &e.kind {
                        if key == "position" && e.value_span.is_some() {
                            return Some((e.key.clone(), value_text.clone()));
                        }
                    }
                }
                None
            })
    }

    pub fn commit_2d_gizmo_position(
        &mut self,
        instance_name: &str,
        new_pos: [f32; 2],
    ) -> Result<(), ForgeAppError> {
        if self.session.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        self.product_ui.gizmo_preview_pos = None;
        let Some((pos_key, _)) = self.find_scene_position_attr(instance_name) else {
            return Err(ForgeAppError::Project(
                forge_project::ProjectError::TargetNotFound(format!("{instance_name}@position")),
            ));
        };
        let token = format!(
            "gizmo-2d-{}-r{}",
            instance_name, self.session.project.revision.seq
        );
        let cs = self.session.project.plan_edit(&EditIntent {
            base_revision: self.session.project.revision.clone(),
            target: pos_key,
            kind: EditKind::SetTuple2(format!("{:.2}", new_pos[0]), format!("{:.2}", new_pos[1])),
            commit_token: token,
        })?;
        let _ = self.session.project.apply_changeset(&cs, None)?;
        self.session.restart_live_session_public()?;
        self.restore_selection_after_edit();
        self.sync_surfaces();
        Ok(())
    }

    pub fn drag_2d_gizmo(
        &mut self,
        axis: GizmoAxis,
        delta_world: [f32; 2],
    ) -> Result<[f32; 2], ForgeAppError> {
        let sel = self
            .product_ui
            .selected_instance
            .clone()
            .ok_or(ForgeAppError::NoPendingCandidate)?;
        let shape = self
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| s.instance_name == sel)
            .cloned()
            .ok_or(ForgeAppError::NoPendingCandidate)?;
        let new_pos = match axis {
            GizmoAxis::X => [shape.x + delta_world[0], shape.y],
            GizmoAxis::Y => [shape.x, shape.y + delta_world[1]],
            GizmoAxis::Free => [shape.x + delta_world[0], shape.y + delta_world[1]],
        };
        self.product_ui.gizmo_preview_pos = Some((sel.clone(), new_pos));
        self.commit_2d_gizmo_position(&sel, new_pos)?;
        Ok(new_pos)
    }

    pub fn commit_3d_gizmo_position(
        &mut self,
        instance_name: &str,
        orig_center: [f32; 3],
        delta: [f32; 3],
    ) -> Result<[f32; 3], ForgeAppError> {
        if self.session.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let Some((pos_key, orig_text)) = self.find_scene_position_attr(instance_name) else {
            return Err(ForgeAppError::Project(
                forge_project::ProjectError::TargetNotFound(format!("{instance_name}@position")),
            ));
        };
        let parts: Vec<String> = orig_text
            .trim()
            .trim_start_matches('(')
            .trim_end_matches(')')
            .split(',')
            .map(|s| s.trim().to_string())
            .collect();
        let target_pos = [
            orig_center[0] + delta[0],
            orig_center[1] + delta[1],
            orig_center[2] + delta[2],
        ];
        let fmt_axis = |idx: usize| -> String {
            if delta[idx].abs() >= 1e-4 {
                format!("{:.2}", target_pos[idx])
            } else if let Some(existing) = parts.get(idx).filter(|s| !s.is_empty()) {
                existing.clone()
            } else {
                format!("{:.2}", orig_center[idx])
            }
        };
        let token = format!(
            "gizmo-3d-{}-r{}",
            instance_name, self.session.project.revision.seq
        );
        let cs = self.session.project.plan_edit(&EditIntent {
            base_revision: self.session.project.revision.clone(),
            target: pos_key,
            kind: EditKind::SetTuple3(fmt_axis(0), fmt_axis(1), fmt_axis(2)),
            commit_token: token,
        })?;
        let _ = self.session.project.apply_changeset(&cs, None)?;
        self.session.restart_live_session_public()?;
        self.restore_selection_after_edit();
        self.sync_surfaces();
        Ok(target_pos)
    }

    /// True whenever Studio creation controls should be composited over the product.
    pub fn overlay_drawn(&self) -> bool {
        self.session.dispatcher.mode != InteractionMode::Play && self.overlay_ui.visible()
    }

    pub fn sync_surfaces(&mut self) {
        self.product_ui.interaction_count = self.product_events_dispatched;
        self.product_ui.hud_visible = self.session.dispatcher.mode != InteractionMode::Play;
        self.product_ui.workbench_open = self.workbench.open;
        // Rebind the AV scene on every live session replacement, including
        // undo/redo. A draft change or a sprite cache refresh needs no rebind.
        if self.product_ui.tree_session != Some(self.session.live.session_id) {
            self.topdown = if self.session.live.profile == ProjectProfileKind::Scene2D {
                TopdownAvSession::start(
                    &self.session.project.source_files,
                    &self.session.project.asset_files,
                )
                .ok()
            } else {
                None
            };
        }
        let revision_changed = self.product_ui.sync_from_session(&mut self.session);
        if self.session.dispatcher.mode != InteractionMode::Play {
            self.play_2d_world = None;
            self.play_3d_world = None;
            self.play_gameplay_3d = None;
            self.play_3d_beacon_light = None;
            self.play_3d_dynamic_visuals.clear();
            self.play_3d_camera_override = None;
            self.play_anim_graph = None;
            self.play_actor_frame = None;
            self.play_hud_summary = None;
            self.play_gameplay = None;
            self.product_ui.play_3d_banner = None;
            if let Some(vp) = self.pre_play_viewport.take() {
                self.session.viewport = vp;
            }
        }
        // Outside Play the verified scene owns every instance's position.
        if let Some(world) = &self.play_2d_world {
            let [sx, sy] = world.player_pos;
            let actor_idx = self
                .product_ui
                .scene_shapes
                .iter()
                .position(|s| {
                    let lower = s.instance_name.to_ascii_lowercase();
                    lower == "scout" || lower == "player" || lower == "hero"
                })
                .or_else(|| (self.product_ui.scene_shapes.len() > 1).then_some(1));
            if let Some(actor) = actor_idx.and_then(|i| self.product_ui.scene_shapes.get_mut(i)) {
                actor.x = sx;
                actor.y = sy;
            }
        }
        if self.session.live.profile == ProjectProfileKind::Scene2D {
            self.product_ui.tilemap = Some(self.tilemap.tilemap.clone());
            self.product_ui.tileset = Some(self.tilemap.tileset.clone());
        }
        self.product_ui.tilemap_paint_active = self.tilemap.active_paint;
        self.product_ui.actor_sprite_override = if self.play_actor_frame.is_some() {
            self.play_actor_frame.clone()
        } else if self.rig_studio.has_persisted_rig {
            Some(self.rig_studio.composite_handle(false))
        } else if self.char_studio.has_persisted_character {
            Some(self.char_studio.composite_handle(
                self.char_studio.preview_frame,
                self.char_studio.preview_facing,
            ))
        } else {
            None
        };
        self.product_ui.play_hud_line = if self.play_debug.enabled {
            self.play_hud_summary.clone()
        } else {
            self.play_gameplay
                .as_ref()
                .map(Gameplay2dRuntime::hud_summary)
                .or_else(|| {
                    self.play_gameplay_3d
                        .as_ref()
                        .map(Gameplay3dRuntime::hud_summary)
                })
        };
        self.product_ui.gameplay_draw = self.play_gameplay.as_ref().map(|g| g.draw_snapshot());
        if self.fx_studio.has_persisted_fx {
            self.product_ui.fx_lighting = Some(self.fx_studio.fx_doc.clone());
            self.product_ui.fx_particles = self
                .fx_studio
                .emitter
                .as_ref()
                .map(|em| {
                    em.particles()
                        .iter()
                        .map(|p| {
                            let u = (p.age / p.max_age.max(0.01)).clamp(0.0, 1.0);
                            let c0 = em.config.color_start;
                            let c1 = em.config.color_end;
                            CanvasParticleDot {
                                pos: [p.pos[0] * 48.0, p.pos[1] * 48.0],
                                rgba: [
                                    c0[0] + (c1[0] - c0[0]) * u,
                                    c0[1] + (c1[1] - c0[1]) * u,
                                    c0[2] + (c1[2] - c0[2]) * u,
                                    (c0[3] + (c1[3] - c0[3]) * u).clamp(0.1, 0.98),
                                ],
                                radius: (2.5 + (1.0 - u) * 2.5).clamp(1.6, 5.5),
                                streak: self.fx_studio.fx_doc.preset == Fx2dPresetKind::Rain,
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
        } else {
            self.product_ui.fx_lighting = None;
            self.product_ui.fx_particles.clear();
        }
        self.product_ui.play_debug = Some(self.play_debug.clone());
        self.product_ui.app_data = self.app_data.clone();
        self.overlay_ui.theme_family = self.settings.theme_family.clone();
        self.overlay_ui.theme_mode = self.settings.theme_mode.clone();
        // An editor can own large animation sheets or previews. Copy them only
        // while visible, but always propagate closing the panel.
        if self.tilemap.active_paint || self.tilemap.tileset_modal_open {
            self.overlay_ui.tilemap = self.tilemap.clone();
        } else {
            self.overlay_ui.tilemap.active_paint = false;
            self.overlay_ui.tilemap.tileset_modal_open = false;
        }
        if self.char_studio.foundry_open
            || self.char_studio.wardrobe_open
            || self.rig_studio.modal_open
        {
            self.overlay_ui.char_studio = self.char_studio.clone();
        } else {
            self.overlay_ui.char_studio.foundry_open = false;
            self.overlay_ui.char_studio.wardrobe_open = false;
        }
        if self.fx_studio.fx_modal_open || self.fx_studio.input_modal_open {
            self.overlay_ui.fx_studio = self.fx_studio.clone();
        } else {
            self.overlay_ui.fx_studio.fx_modal_open = false;
            self.overlay_ui.fx_studio.input_modal_open = false;
        }
        if self.anim_studio.modal_open {
            self.overlay_ui.anim_studio = self.anim_studio.clone();
        } else {
            self.overlay_ui.anim_studio.modal_open = false;
        }
        if self.rig_studio.modal_open {
            self.overlay_ui.rig_studio = self.rig_studio.clone();
        } else {
            self.overlay_ui.rig_studio.modal_open = false;
        }
        if self.gameplay3d_studio.modal_open {
            self.overlay_ui.gameplay3d_studio = self.gameplay3d_studio.clone();
        } else {
            self.overlay_ui.gameplay3d_studio.modal_open = false;
        }
        self.overlay_ui.sync_from_session(&self.session);
        self.overlay_ui.read_only = self
            .session
            .selection
            .as_ref()
            .is_some_and(|s| s.is_readonly);
        let selected = self
            .session
            .selection
            .as_ref()
            .and_then(|s| s.source_key.as_ref())
            .and_then(|k| self.session.project.source_index.get(k));
        self.overlay_ui.tool_kind = crate::toolkit::ToolKind::resolve(
            self.session.live.profile,
            self.component_hit.as_ref().map(|hit| hit.tag.as_str()),
            selected.map(|s| &s.kind),
        );
        if !self.overlay_ui.has_selection {
            self.overlay_ui.anchor = None;
            self.overlay_ui.inspector_open = false;
        }
        if revision_changed {
            self.authoring
                .sync_from_session(&self.session, self.memory_store.as_ref());
        } else {
            self.authoring
                .sync_current_fields(&self.session, self.memory_store.as_ref());
        }
        self.overlay_ui.authoring = self.authoring.clone();
        if self
            .workbench
            .sync_visible_panels(&mut self.session, self.memory_store.as_ref())
        {
            let shown = &self.overlay_ui.workbench;
            if shown.editor_rel_path != self.workbench.editor_rel_path
                || shown.editor_buffer != self.workbench.editor_buffer
            {
                self.overlay_ui.source_editor =
                    SourceEditorContent::with_text(&self.workbench.editor_buffer);
            }
            self.overlay_ui.workbench = self.workbench.clone();
        } else {
            self.overlay_ui.workbench.open = false;
        }
        if revision_changed || self.export_modal.open {
            self.export_modal.sync_from_session(&self.session);
        }
        self.overlay_ui.export_modal = self.export_modal.clone();
        self.product_ui.inspector_visible = self.overlay_ui.inspector_visible();
        self.selected_node = self
            .session
            .selection
            .as_ref()
            .and_then(|s| s.source_key.as_ref().map(SourceKey::canonical));
    }

    fn pull_overlay_drafts(&mut self) {
        self.overlay_ui.drafts_changed = false;
        self.authoring.ai_prompt = self.overlay_ui.authoring.ai_prompt.clone();
        for (dst, src) in self
            .authoring
            .fields
            .iter_mut()
            .zip(self.overlay_ui.authoring.fields.iter())
        {
            if dst.key == src.key {
                if dst.draft != src.draft {
                    dst.error = None;
                }
                dst.draft = src.draft.clone();
            }
        }
        if self.overlay_ui.workbench.open {
            self.workbench.editor_rel_path = self.overlay_ui.workbench.editor_rel_path.clone();
            if self.overlay_ui.workbench.editor_dirty {
                self.workbench.editor_buffer = self.overlay_ui.workbench.editor_buffer.clone();
                self.workbench.editor_dirty = true;
            }
            self.workbench.memory_new_draft = self.overlay_ui.workbench.memory_new_draft.clone();
            for (dst, src) in self
                .workbench
                .memory_entries
                .iter_mut()
                .zip(self.overlay_ui.workbench.memory_entries.iter())
            {
                if dst.id == src.id {
                    dst.draft = src.draft.clone();
                }
            }
            self.workbench.rename_module = self.overlay_ui.workbench.rename_module.clone();
            self.workbench.rename_old = self.overlay_ui.workbench.rename_old.clone();
            self.workbench.rename_new = self.overlay_ui.workbench.rename_new.clone();
            self.workbench.asset_source_path = self.overlay_ui.workbench.asset_source_path.clone();
            self.workbench.asset_rel_path = self.overlay_ui.workbench.asset_rel_path.clone();
            self.workbench.asset_license = self.overlay_ui.workbench.asset_license.clone();
        }
        self.export_modal.product_name = self.overlay_ui.export_modal.product_name.clone();
        self.export_modal.output_dir = self.overlay_ui.export_modal.output_dir.clone();
        if self.overlay_ui.anim_studio.modal_open {
            self.anim_studio
                .ai_prompt
                .clone_from(&self.overlay_ui.anim_studio.ai_prompt);
        }
        if self.overlay_ui.char_studio.foundry_open || self.overlay_ui.char_studio.wardrobe_open {
            self.char_studio
                .gear_prompt
                .clone_from(&self.overlay_ui.char_studio.gear_prompt);
        }
    }

    /// Drain widget messages emitted by `IcedSurface` passes while enforcing a
    /// strict single receiver per frame.
    pub fn apply_surface_messages(&mut self) -> Result<(), ForgeAppError> {
        // Draft-only changes have no command to dispatch. Copy them back
        // before returning, without re-observing the product or rebuilding panels.
        if self.overlay_ui.drafts_changed {
            self.pull_overlay_drafts();
        }
        if self.overlay_ui.pending_msgs.is_empty()
            && self.overlay_ui.pending_msg.is_none()
            && !self.product_ui.has_pending_input()
        {
            return Ok(());
        }
        let mut msgs = std::mem::take(&mut self.overlay_ui.pending_msgs);
        if msgs.is_empty() {
            if let Some(single) = self.overlay_ui.pending_msg.take() {
                msgs.push(single);
            }
        } else {
            self.overlay_ui.pending_msg = None;
        }

        if !msgs.is_empty() {
            self.product_ui.pending_clicked.take();
            self.product_ui.pending_input.take();
            self.product_ui.pending_app_action.take();
            self.product_ui.pending_bool.take();
            self.product_ui.pending_slider.take();
            self.product_ui.pending_select.take();
            for msg in msgs {
                self.handle_overlay_msg(msg)?;
            }
        } else {
            let mut app_data_dirty = false;
            if let Some((field, val)) = self.product_ui.pending_input.take() {
                self.product_ui.states.insert(field.clone(), val.clone());
                self.app_data.set_str(&field, &val);
                app_data_dirty = true;
                let matched =
                    self.session
                        .project
                        .source_index
                        .entries
                        .iter()
                        .find_map(|e| match &e.kind {
                            SourceEntryKind::Handler { msg }
                                if msg.eq_ignore_ascii_case("InputChanged")
                                    || msg.eq_ignore_ascii_case(&format!("Set{field}")) =>
                            {
                                Some(msg.clone())
                            }
                            _ => None,
                        });
                if let Some(m) = matched {
                    let _ = dispatch_product_both(&mut self.session, &m);
                }
            }
            if let Some((field, val)) = self.product_ui.pending_bool.take() {
                self.app_data.set_bool(&field, val);
                app_data_dirty = true;
                self.product_events_dispatched += 1;
            }
            if let Some((field, val)) = self.product_ui.pending_slider.take() {
                self.app_data.set_f32(&field, val);
                app_data_dirty = true;
                self.product_events_dispatched += 1;
            }
            if let Some((field, val)) = self.product_ui.pending_select.take() {
                self.app_data.set_str(&field, &val);
                app_data_dirty = true;
                self.product_events_dispatched += 1;
            }
            if let Some(act) = self.product_ui.pending_app_action.take() {
                if self
                    .app_data
                    .dispatch_action(&act, &mut self.product_ui.input_drafts)
                {
                    app_data_dirty = true;
                    self.product_events_dispatched += 1;
                }
            }
            if let Some(evt) = self.product_ui.pending_clicked.take() {
                if evt.starts_with('@') {
                    if self
                        .app_data
                        .dispatch_action(&evt, &mut self.product_ui.input_drafts)
                    {
                        app_data_dirty = true;
                        self.product_events_dispatched += 1;
                    }
                } else if matches!(
                    self.session.dispatcher.mode,
                    InteractionMode::Create | InteractionMode::Play
                ) && dispatch_product_both(&mut self.session, &evt)
                {
                    self.product_events_dispatched += 1;
                }
            }
            if app_data_dirty {
                self.save_app_changes()?;
            }
        }
        self.sync_surfaces();
        Ok(())
    }

    pub fn handle_overlay_msg(&mut self, msg: StudioOverlayMsg) -> Result<(), ForgeAppError> {
        self.pull_overlay_drafts();
        if !matches!(&msg, StudioOverlayMsg::ToggleCommands) {
            self.overlay_ui.command_open = false;
        }
        match msg {
            StudioOverlayMsg::ToggleCommands => {
                if self.session.dispatcher.mode != InteractionMode::Play {
                    self.overlay_ui.command_open = !self.overlay_ui.command_open;
                }
            }
            StudioOverlayMsg::ToggleAiBar => {
                if self.session.dispatcher.mode != InteractionMode::Play {
                    self.overlay_ui.ai_open = !self.overlay_ui.ai_open;
                    self.overlay_ui.inspector_open = false;
                }
            }
            StudioOverlayMsg::DismissToolkit => self.dismiss_active_modals(),
            StudioOverlayMsg::SetMode(mode) => {
                if mode != InteractionMode::Edit {
                    self.clear_selection();
                    self.overlay_ui.ai_open = false;
                    self.workbench.open = false;
                }
                self.session.set_mode(mode);
                if mode == InteractionMode::Play {
                    self.play_2d_world = None;
                    self.play_3d_world = None;
                    self.play_gameplay_3d = None;
                    self.play_3d_beacon_light = None;
                    self.play_3d_dynamic_visuals.clear();
                    self.play_3d_camera_override = None;
                    self.play_anim_graph = None;
                    self.play_actor_frame = None;
                    self.anim_studio.modal_open = false;
                    self.char_studio.foundry_open = false;
                    self.char_studio.wardrobe_open = false;
                    self.rig_studio.modal_open = false;
                    self.fx_studio.fx_modal_open = false;
                    self.fx_studio.input_modal_open = false;
                    self.gameplay3d_studio.modal_open = false;
                    self.input_held_codes.clear();
                    self.input_state = InputState2D::new(self.fx_studio.input_doc.clone());
                    self.play_debug.recent_events.clear();
                    if self.session.live.profile == ProjectProfileKind::View3d {
                        self.ensure_play_3d_world();
                    } else if self.session.live.profile == ProjectProfileKind::Scene2D {
                        if self.pre_play_viewport.is_none() {
                            self.pre_play_viewport = Some(self.session.viewport);
                        }
                        if let Some(doc) = load_gameplay2d_doc(&self.session.project.roots.root) {
                            self.gameplay_doc = Some(doc);
                        }
                        self.play_gameplay =
                            self.gameplay_doc.clone().map(Gameplay2dRuntime::from_doc);
                        self.ensure_play_2d_world();
                        self.play_anim_graph = Some(self.anim_studio.doc.to_graph());
                        if self.rig_studio.has_persisted_rig {
                            self.play_actor_frame = Some(self.rig_studio.composite_handle(false));
                        } else if self.char_studio.has_persisted_character {
                            self.play_actor_frame = Some(self.char_studio.composite_handle(
                                self.char_studio.preview_frame,
                                self.char_studio.preview_facing,
                            ));
                        }
                        self.play_hud_summary = Some(
                            self.play_gameplay
                                .as_ref()
                                .map(|gp| {
                                    format!(
                                        "{} | PLAY 60Hz | Ready (WASD/Arrows)",
                                        gp.hud_summary()
                                    )
                                })
                                .unwrap_or_else(|| "PLAY 60Hz | Ready (WASD/Arrows)".into()),
                        );
                    }
                } else {
                    self.play_2d_world = None;
                    self.play_3d_world = None;
                    self.play_gameplay_3d = None;
                    self.play_3d_beacon_light = None;
                    self.play_3d_dynamic_visuals.clear();
                    self.play_3d_camera_override = None;
                    self.product_ui.play_3d_banner = None;
                    self.play_anim_graph = None;
                    self.play_actor_frame = None;
                    self.play_hud_summary = None;
                    self.play_gameplay = None;
                    if let Some(vp) = self.pre_play_viewport.take() {
                        self.session.viewport = vp;
                    }
                }
            }
            StudioOverlayMsg::CycleThemeFamily => {
                let next = ThemeFamily::from_name(&self.settings.theme_family).next();
                self.settings.theme_family = next.as_str().to_string();
            }
            StudioOverlayMsg::ToggleThemeMode => {
                let next = ThemeMode::from_name(&self.settings.theme_mode).next_toggle();
                self.settings.theme_mode = next.as_str().to_string();
            }
            StudioOverlayMsg::SelectThemeFamily(family) => {
                self.settings.theme_family = ThemeFamily::from_name(&family).as_str().to_string();
            }
            StudioOverlayMsg::SelectThemeMode(mode) => {
                self.settings.theme_mode = ThemeMode::from_name(&mode).as_str().to_string();
            }
            StudioOverlayMsg::SetTheme { family, mode } => {
                self.settings.theme_family = ThemeFamily::from_name(&family).as_str().to_string();
                self.settings.theme_mode = ThemeMode::from_name(&mode).as_str().to_string();
            }
            StudioOverlayMsg::ToggleInspector => {
                self.overlay_ui.inspector_open =
                    self.session.selection.is_some() && !self.overlay_ui.inspector_open;
                self.overlay_ui.ai_open = false;
            }
            StudioOverlayMsg::ToggleSettingsModal => {
                self.overlay_ui.settings_open = !self.overlay_ui.settings_open;
                if self.overlay_ui.settings_open {
                    self.export_modal.open = false;
                    self.overlay_ui.studios_menu_open = false;
                    self.tilemap.tileset_modal_open = false;
                    self.anim_studio.modal_open = false;
                    self.char_studio.foundry_open = false;
                    self.char_studio.wardrobe_open = false;
                    self.rig_studio.modal_open = false;
                    self.fx_studio.fx_modal_open = false;
                    self.fx_studio.input_modal_open = false;
                }
            }
            StudioOverlayMsg::CloseSettingsModal => {
                self.overlay_ui.settings_open = false;
            }
            StudioOverlayMsg::AcceptPreview => {
                if self.session.candidate.is_some() {
                    let _ = self.session.accept_preview_live(None)?;
                    self.restore_selection_after_edit();
                } else if self.authoring.pending_proposal.is_some() {
                    self.accept_ai_proposal()?;
                }
            }
            StudioOverlayMsg::ExportAc => {
                self.export_modal.backend = OutputBackend::Ac;
                self.export_modal.open = true;
                self.overlay_ui.settings_open = false;
                self.overlay_ui.studios_menu_open = false;
                self.tilemap.tileset_modal_open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.foundry_open = false;
                self.char_studio.wardrobe_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.fx_modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.overlay_ui.export_status = "Export AC ready via Studio".into();
            }
            StudioOverlayMsg::ExportA2r => {
                self.export_modal.backend = OutputBackend::A2r;
                self.export_modal.open = true;
                self.overlay_ui.settings_open = false;
                self.overlay_ui.studios_menu_open = false;
                self.tilemap.tileset_modal_open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.foundry_open = false;
                self.char_studio.wardrobe_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.fx_modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.overlay_ui.export_status = "Export A2R ready via Studio".into();
            }
            StudioOverlayMsg::ConfirmReset => {
                if let Some(pending) = &self.session.pending_reset {
                    let is_editor = pending.changeset.commit_token.starts_with("wb-src-");
                    if is_editor
                        && !pending.changeset.edits.iter().any(|edit| {
                            Some(edit.rel_path.as_str())
                                == self.workbench.editor_rel_path.as_deref()
                                && edit.new_bytes == self.workbench.editor_buffer.as_bytes()
                        })
                    {
                        self.session.cancel_incompatible_reset();
                        self.workbench.editor_status =
                            "Draft changed. Save again to review the reset.".into();
                    } else {
                        let ai_reset = pending
                            .changeset
                            .commit_token
                            .strip_prefix("agent-")
                            .map(|id| (id.to_owned(), Self::changed_paths(&pending.changeset)));
                        self.session.confirm_incompatible_reset(None, !is_editor)?;
                        if is_editor {
                            self.workbench.revert_editor(&self.session.project);
                            self.workbench.diagnostics.clear();
                            self.workbench.editor_status = "Saved and restarted.".into();
                        } else if let Some((job_id, paths)) = ai_reset {
                            self.finish_ai_proposal(&job_id, &paths)?;
                        }
                        self.restore_selection_after_edit();
                    }
                }
            }
            StudioOverlayMsg::CancelReset => {
                if self
                    .session
                    .pending_reset
                    .as_ref()
                    .is_some_and(|pending| pending.changeset.commit_token.starts_with("agent-"))
                {
                    self.authoring.ai_status = "Reset cancelled. Proposal not applied.".into();
                }
                self.session.cancel_incompatible_reset();
                if self.workbench.editor_dirty {
                    self.workbench.editor_status = "Reset cancelled. Draft preserved.".into();
                }
            }
            StudioOverlayMsg::ReturnHome => {
                self.overlay_ui.return_home_requested = true;
            }
            StudioOverlayMsg::Undo => {
                let _ = self.perform_undo()?;
            }
            StudioOverlayMsg::Redo => {
                let _ = self.perform_redo()?;
            }
            StudioOverlayMsg::InspectorDraftChanged(idx, val) => {
                if let Some(f) = self.authoring.fields.get_mut(idx) {
                    f.draft = val;
                    f.error = None;
                }
            }
            StudioOverlayMsg::ApplyInspectorField(idx) => {
                if let Err(err) = self.apply_inspector_field(idx) {
                    if let Some(field) = self.authoring.fields.get_mut(idx) {
                        field.error = Some(err.to_string());
                    }
                    self.sync_surfaces();
                    return Err(err);
                }
            }
            StudioOverlayMsg::AiPromptChanged(val) => {
                self.authoring.ai_prompt = val;
            }
            StudioOverlayMsg::SetAiScopeTier(tier) => {
                self.authoring.ai_scope_tier = tier;
            }
            StudioOverlayMsg::AskAi => {
                self.overlay_ui.ai_open = true;
                self.ask_ai_from_bar();
            }
            StudioOverlayMsg::CancelAi => {
                self.cancel_ai();
            }
            StudioOverlayMsg::AcceptAiProposal => {
                self.accept_ai_proposal()?;
            }
            StudioOverlayMsg::RejectAiProposal => {
                self.reject_ai_proposal();
            }
            StudioOverlayMsg::ConfirmScope => {
                self.confirm_scope_modal();
            }
            StudioOverlayMsg::FallbackSingleScope => {
                self.fallback_single_scope_modal();
            }
            StudioOverlayMsg::CancelScope => {
                self.authoring.scope_modal = None;
                self.authoring.ai_status = "Scope cancelled; no changes applied.".into();
            }
            StudioOverlayMsg::TriggerSlot(idx) => {
                self.trigger_slot_action(idx, None);
            }
            StudioOverlayMsg::UseSlotRecommendation(idx) => {
                self.trigger_slot_action(idx, Some(SlotAnswer::UseRecommendation));
            }
            StudioOverlayMsg::DeferSlot(idx) => {
                self.trigger_slot_action(idx, Some(SlotAnswer::DeferLater));
            }
            StudioOverlayMsg::AcceptSlotProposal(idx) => {
                self.accept_slot_proposal_action(idx);
            }
            StudioOverlayMsg::ToggleWorkbench => {
                self.workbench.open = !self.workbench.open;
            }
            StudioOverlayMsg::SelectWorkbenchTab(tab) => {
                self.workbench.open = true;
                self.workbench.tab = tab;
            }
            StudioOverlayMsg::SelectWorkbenchFile(idx) => {
                self.workbench.select_file(&self.session.project, idx);
            }
            StudioOverlayMsg::SourceEditorChanged(val) => {
                if self.workbench.editor_rel_path.is_none() {
                    self.workbench.sync_from_project(&self.session.project);
                }
                self.workbench.set_editor_buffer(val);
            }
            StudioOverlayMsg::SourceEditorAction(_) => {}
            StudioOverlayMsg::SourceEditorSave => {
                if self.workbench.save_source_editor(&mut self.session)? {
                    self.restore_selection_after_edit();
                }
            }
            StudioOverlayMsg::SourceEditorRevert => {
                if self
                    .session
                    .pending_reset
                    .as_ref()
                    .is_some_and(|p| p.changeset.commit_token.starts_with("wb-src-"))
                {
                    self.session.cancel_incompatible_reset();
                }
                self.workbench.revert_editor(&self.session.project);
            }
            StudioOverlayMsg::JumpToDiagnostic(idx) => {
                let line = self
                    .workbench
                    .jump_to_diagnostic(&self.session.project, idx);
                self.sync_surfaces();
                if let Some(line) = line {
                    self.overlay_ui.source_editor =
                        SourceEditorContent::at_line(&self.workbench.editor_buffer, line);
                }
                return Ok(());
            }
            StudioOverlayMsg::AskAiFixDiagnostics => {
                self.ask_ai_fix_diagnostics();
            }
            StudioOverlayMsg::SelectHierarchyNode(idx) => {
                self.select_hierarchy_node(idx);
            }
            StudioOverlayMsg::MemoryNewDraftChanged(val) => {
                self.workbench.memory_new_draft = val;
            }
            StudioOverlayMsg::AddMemoryEntry => {
                self.workbench
                    .add_memory(&self.session, &mut self.memory_store);
            }
            StudioOverlayMsg::MemoryEntryDraftChanged(idx, val) => {
                if let Some(m) = self.workbench.memory_entries.get_mut(idx) {
                    m.draft = val;
                }
            }
            StudioOverlayMsg::SaveMemoryEntry(idx) => {
                self.workbench
                    .save_memory_entry(idx, &self.session, &mut self.memory_store);
            }
            StudioOverlayMsg::DeleteMemoryEntry(idx) => {
                self.workbench
                    .delete_memory_entry(idx, &mut self.memory_store);
            }
            StudioOverlayMsg::RenameModuleChanged(val) => {
                self.workbench.rename_module = val;
            }
            StudioOverlayMsg::RenameOldChanged(val) => {
                self.workbench.rename_old = val;
            }
            StudioOverlayMsg::RenameNewChanged(val) => {
                self.workbench.rename_new = val;
            }
            StudioOverlayMsg::PreviewCrossFileRename => {
                self.workbench.preview_rename(&self.session.project);
            }
            StudioOverlayMsg::ApplyCrossFileRename => {
                self.workbench.apply_rename(&mut self.session);
                self.restore_selection_after_edit();
            }
            StudioOverlayMsg::AssetSourceChanged(val) => {
                self.workbench.asset_source_path = val;
            }
            StudioOverlayMsg::BrowseAssetFile => {
                if let Some(path) = self.file_dialog.pick_open_file(
                    "Select Asset File",
                    &[
                        ("Assets", "*.png;*.json;*.glb;*.gltf;*.ogg;*.wav"),
                        ("All Files", "*.*"),
                    ],
                ) {
                    let s = path.to_string_lossy().into_owned();
                    let lower = s.to_ascii_lowercase();
                    if lower.ends_with(".glb") || lower.ends_with(".gltf") {
                        self.workbench.asset_kind = AssetKind::Glb;
                    } else if lower.ends_with(".ogg") {
                        self.workbench.asset_kind = AssetKind::Ogg;
                    } else if lower.ends_with(".wav") {
                        self.workbench.asset_kind = AssetKind::Wav;
                    } else if lower.ends_with(".json") {
                        self.workbench.asset_kind = AssetKind::MeshJson;
                    } else if lower.ends_with(".png") {
                        self.workbench.asset_kind = AssetKind::Png;
                    }
                    self.workbench.asset_source_path = s;
                }
            }
            StudioOverlayMsg::AssetKindChanged(kind) => {
                self.workbench.asset_kind = kind;
            }
            StudioOverlayMsg::AssetRelPathChanged(val) => {
                self.workbench.asset_rel_path = val;
            }
            StudioOverlayMsg::AssetLicenseChanged(val) => {
                self.workbench.asset_license = val;
            }
            StudioOverlayMsg::ImportAsset => {
                self.workbench
                    .import_asset(&mut self.session, &mut self.asset_generations);
            }
            StudioOverlayMsg::UndoLastAsset => {
                self.workbench
                    .undo_last_asset(&mut self.session, &mut self.asset_generations);
            }
            StudioOverlayMsg::AuditionAsset(idx) => {
                if let Some(rel) = self.workbench.assets.get(idx).map(|a| a.rel_path.clone()) {
                    if let Err(err) = self.audition_audio_asset(&rel) {
                        self.workbench.asset_error = Some(err.clone());
                        self.workbench.asset_status = format!("Audio playback failed: {err}");
                    }
                }
            }
            StudioOverlayMsg::InsertGlbAsset(idx) => {
                if let Some(inst_name) = self.workbench.insert_glb_asset(&mut self.session, idx) {
                    self.workbench
                        .sync_runtime_panels(&mut self.session, self.memory_store.as_ref());
                    if let Some(h_idx) = self
                        .workbench
                        .hierarchy_nodes
                        .iter()
                        .position(|n| n.instance_name == inst_name)
                    {
                        self.select_hierarchy_node(h_idx);
                    }
                    self.authoring.force_refresh_inspector_drafts(&self.session);
                }
            }
            StudioOverlayMsg::ToggleExportModal => {
                self.export_modal.open = !self.export_modal.open;
                if self.export_modal.open {
                    self.overlay_ui.settings_open = false;
                    self.overlay_ui.studios_menu_open = false;
                    self.tilemap.tileset_modal_open = false;
                    self.anim_studio.modal_open = false;
                    self.char_studio.foundry_open = false;
                    self.char_studio.wardrobe_open = false;
                    self.rig_studio.modal_open = false;
                    self.fx_studio.fx_modal_open = false;
                    self.fx_studio.input_modal_open = false;
                }
            }
            StudioOverlayMsg::CloseExportModal => {
                self.export_modal.open = false;
            }
            StudioOverlayMsg::ExportNameChanged(val) => {
                self.export_modal.product_name = val;
            }
            StudioOverlayMsg::ExportDirChanged(val) => {
                self.export_modal.output_dir = val;
            }
            StudioOverlayMsg::AnimAiPromptChanged(val) => {
                self.anim_studio.ai_prompt = val;
            }
            StudioOverlayMsg::GearPromptChanged(val) => {
                self.char_studio.gear_prompt = val;
            }
            StudioOverlayMsg::BrowseExportDir => {
                if let Some(folder) = self
                    .file_dialog
                    .pick_folder("Select Standalone Export Folder")
                {
                    self.export_modal.output_dir = folder.to_string_lossy().into_owned();
                }
            }
            StudioOverlayMsg::ExportBackendSelected(backend) => {
                self.export_modal.backend = backend;
            }
            StudioOverlayMsg::BuildExportBundle => {
                self.start_export_bundle_async();
            }
            StudioOverlayMsg::CancelExport => {
                self.cancel_export_bundle();
            }
            StudioOverlayMsg::OpenExportDir => {
                let target_dir = self
                    .export_modal
                    .last_bundle_dir
                    .clone()
                    .or_else(|| {
                        self.export_modal
                            .last_built_exe
                            .as_ref()
                            .and_then(|p| p.parent().map(PathBuf::from))
                    })
                    .or_else(|| {
                        (!self.export_modal.output_dir.trim().is_empty())
                            .then(|| PathBuf::from(self.export_modal.output_dir.trim()))
                    });
                if let Some(dir) = target_dir {
                    self.export_modal.last_opened_dir = Some(dir.clone());
                    if std::env::var("AUTOFORGE_NO_EXPLORER").ok().as_deref() != Some("1")
                        && dir.exists()
                    {
                        let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                    }
                }
            }
            StudioOverlayMsg::ToggleStudiosMenu => {
                self.overlay_ui.studios_menu_open = !self.overlay_ui.studios_menu_open;
                if self.overlay_ui.studios_menu_open {
                    self.overlay_ui.settings_open = false;
                    self.export_modal.open = false;
                    self.tilemap.tileset_modal_open = false;
                    self.anim_studio.modal_open = false;
                    self.char_studio.foundry_open = false;
                    self.char_studio.wardrobe_open = false;
                    self.rig_studio.modal_open = false;
                    self.fx_studio.fx_modal_open = false;
                    self.fx_studio.input_modal_open = false;
                }
            }
            StudioOverlayMsg::CloseStudiosMenu => {
                self.overlay_ui.studios_menu_open = false;
            }
            StudioOverlayMsg::OpenTileSetStudio => {
                self.overlay_ui.studios_menu_open = false;
                self.overlay_ui.settings_open = false;
                self.export_modal.open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.foundry_open = false;
                self.char_studio.wardrobe_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.fx_modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.tilemap.tileset_modal_open = true;
            }
            StudioOverlayMsg::CloseTileSetStudio => {
                self.tilemap.tileset_modal_open = false;
            }
            StudioOverlayMsg::ToggleTileMapPaint => {
                self.overlay_ui.studios_menu_open = false;
                self.tilemap.tileset_modal_open = false;
                self.tilemap.active_paint = !self.tilemap.active_paint;
            }
            StudioOverlayMsg::CloseTileMapPaint => {
                self.tilemap.active_paint = false;
            }
            StudioOverlayMsg::SetTileTool(tool) => {
                self.tilemap.tool = tool;
            }
            StudioOverlayMsg::SelectTileId(tid) => {
                self.tilemap.selected_tile_id = tid;
            }
            StudioOverlayMsg::SelectTileTerrain(tid) => {
                self.tilemap.selected_terrain = tid;
                if tid == 1 {
                    self.tilemap.selected_tile_id = 1;
                    self.tilemap.selected_layer = 0;
                } else {
                    self.tilemap.selected_tile_id = 4;
                    self.tilemap.selected_layer = if self.tilemap.tilemap.layers.len() > 1 {
                        1
                    } else {
                        0
                    };
                }
            }
            StudioOverlayMsg::SelectTileLayer(layer_idx) => {
                if layer_idx < self.tilemap.tilemap.layers.len() {
                    self.tilemap.selected_layer = layer_idx;
                }
            }
            StudioOverlayMsg::SetTileGridSize(px) => {
                self.tilemap.set_tile_px(px);
            }
            StudioOverlayMsg::SetAutoTileMode(mode) => {
                self.tilemap.set_autotile_mode(mode);
            }
            StudioOverlayMsg::SetMotionMode2d(pm) => {
                self.tilemap.motion_mode = pm;
                self.tilemap.status = format!("Physics mode: {:?}", pm);
            }
            StudioOverlayMsg::ToggleSelectedTileSolid => {
                self.tilemap.toggle_selected_tile_solid();
            }
            StudioOverlayMsg::TileMapUndo => {
                let _ = self.tilemap.undo();
            }
            StudioOverlayMsg::TileMapRedo => {
                let _ = self.tilemap.redo();
            }
            StudioOverlayMsg::SaveTileSet => {
                let root = self.session.project.roots.root.clone();
                if let Err(err) = self.tilemap.save_tileset(&root) {
                    self.tilemap.status = format!("TileSet save failed: {err}");
                } else {
                    self.sync_tilemap_project_assets();
                }
            }
            StudioOverlayMsg::SaveTileMap => {
                let root = self.session.project.roots.root.clone();
                if let Err(err) = self.tilemap.save_all(&root) {
                    self.tilemap.status = format!("TileMap save failed: {err}");
                } else {
                    self.sync_tilemap_project_assets();
                }
            }
            StudioOverlayMsg::OpenAnimStudio => {
                self.overlay_ui.studios_menu_open = false;
                self.overlay_ui.settings_open = false;
                self.export_modal.open = false;
                self.tilemap.tileset_modal_open = false;
                self.char_studio.foundry_open = false;
                self.char_studio.wardrobe_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.fx_modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.anim_studio.modal_open = true;
                let root = self.session.project.roots.root.clone();
                self.anim_studio
                    .reload_sheet(&root, &self.session.project.asset_files);
            }
            StudioOverlayMsg::CloseAnimStudio => {
                self.anim_studio.modal_open = false;
            }
            StudioOverlayMsg::AnimTogglePlay => {
                self.anim_studio.playing = !self.anim_studio.playing;
            }
            StudioOverlayMsg::AnimPrevFrame => {
                self.anim_studio.step_manual(-1);
            }
            StudioOverlayMsg::AnimNextFrame => {
                self.anim_studio.step_manual(1);
            }
            StudioOverlayMsg::AnimToggleOnion => {
                self.anim_studio.onion_skin = !self.anim_studio.onion_skin;
            }
            StudioOverlayMsg::AnimSetSpeed(spd) => {
                self.anim_studio.speed = spd;
            }
            StudioOverlayMsg::AnimSetSliceGrid(cols, rows) => {
                self.anim_studio.set_grid(cols, rows);
            }
            StudioOverlayMsg::AnimSelectClip(idx) => {
                self.anim_studio.select_clip_index(idx);
            }
            StudioOverlayMsg::AnimSetAiFrames(n) => {
                self.anim_studio.ai_frame_count = n;
            }
            StudioOverlayMsg::AnimGenerateAiKeyframes => {
                let root = self.session.project.roots.root.clone();
                match self.anim_studio.generate_ai_keyframes(&root) {
                    Ok(()) => {
                        self.sync_anim_project_assets();
                        self.play_anim_graph = Some(self.anim_studio.doc.to_graph());
                    }
                    Err(err) => {
                        self.anim_studio.status = format!("AI gen failed: {err}");
                    }
                }
            }
            StudioOverlayMsg::SaveAnimDoc => {
                let root = self.session.project.roots.root.clone();
                match self.anim_studio.save(&root) {
                    Ok(()) => {
                        self.sync_anim_project_assets();
                        self.play_anim_graph = Some(self.anim_studio.doc.to_graph());
                    }
                    Err(err) => {
                        self.anim_studio.status = format!("Anim save failed: {err}");
                    }
                }
            }
            StudioOverlayMsg::OpenCharFoundry => {
                self.overlay_ui.studios_menu_open = false;
                self.overlay_ui.settings_open = false;
                self.export_modal.open = false;
                self.tilemap.tileset_modal_open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.wardrobe_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.fx_modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.char_studio.foundry_open = true;
            }
            StudioOverlayMsg::CloseCharFoundry => {
                self.char_studio.foundry_open = false;
            }
            StudioOverlayMsg::OpenWardrobeStudio => {
                self.overlay_ui.studios_menu_open = false;
                self.overlay_ui.settings_open = false;
                self.export_modal.open = false;
                self.tilemap.tileset_modal_open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.foundry_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.fx_modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.char_studio.wardrobe_open = true;
            }
            StudioOverlayMsg::CloseWardrobeStudio => {
                self.char_studio.wardrobe_open = false;
            }
            StudioOverlayMsg::CharRandomize => {
                self.char_studio.randomize_next();
            }
            StudioOverlayMsg::CharStepSeed(delta) => {
                self.char_studio.step_seed(delta);
            }
            StudioOverlayMsg::CharCycleFace => {
                self.char_studio.cycle_face(1);
            }
            StudioOverlayMsg::CharCycleHair => {
                self.char_studio.cycle_hair(1);
            }
            StudioOverlayMsg::CharSetSkin(idx) => {
                self.char_studio.set_skin(idx);
            }
            StudioOverlayMsg::CharSetHairColor(idx) => {
                self.char_studio.set_hair_color(idx);
            }
            StudioOverlayMsg::CharSetEyeColor(idx) => {
                self.char_studio.set_eye_color(idx);
            }
            StudioOverlayMsg::CharSetBodyBuild(idx) => {
                self.char_studio.set_body_build(idx);
            }
            StudioOverlayMsg::CharAdjustHeight(delta) => {
                self.char_studio.adjust_height(delta);
            }
            StudioOverlayMsg::CharCycleFacing => {
                self.char_studio.cycle_facing();
            }
            StudioOverlayMsg::CharStepFrame => {
                self.char_studio.step_preview_frame();
            }
            StudioOverlayMsg::CharBatchNpcs => {
                let root = self.session.project.roots.root.clone();
                if let Err(err) = self.char_studio.generate_batch_npcs(&root, 4) {
                    self.char_studio.status = format!("Batch NPC failed: {err}");
                } else {
                    self.sync_char_project_assets();
                }
            }
            StudioOverlayMsg::CharSelectChar(id) => {
                let root = self.session.project.roots.root.clone();
                self.char_studio.select_character(&root, &id);
            }
            StudioOverlayMsg::SaveCharStudio | StudioOverlayMsg::SaveWardrobeStudio => {
                let root = self.session.project.roots.root.clone();
                if let Err(err) = self.char_studio.save_all(&root) {
                    self.char_studio.status = format!("Character save failed: {err}");
                } else {
                    self.sync_char_project_assets();
                }
            }
            StudioOverlayMsg::GearSelectSlot(slot) => {
                self.char_studio.select_slot(slot);
            }
            StudioOverlayMsg::GearEquipIndex(idx) => {
                let item_id = self
                    .char_studio
                    .registry
                    .items_for_slot(self.char_studio.selected_slot)
                    .get(idx)
                    .map(|i| i.item.id.clone());
                if let Some(id) = item_id {
                    self.char_studio.equip_item(&id);
                }
            }
            StudioOverlayMsg::GearUnequipSlot => {
                let slot = self.char_studio.selected_slot;
                self.char_studio.unequip_slot(slot);
            }
            StudioOverlayMsg::GearGenerate => {
                self.char_studio.generate_gear_for_slot();
            }
            StudioOverlayMsg::GearSetTint(idx) => {
                self.char_studio.set_equipped_tint(idx);
            }
            StudioOverlayMsg::GearAdjustStat(stat, delta) => {
                self.char_studio.adjust_equipped_stat(stat, delta);
            }
            StudioOverlayMsg::GearCycleQuality => {
                self.char_studio.cycle_equipped_quality();
            }
            StudioOverlayMsg::OpenRigStudio => {
                self.overlay_ui.studios_menu_open = false;
                self.overlay_ui.settings_open = false;
                self.export_modal.open = false;
                self.tilemap.tileset_modal_open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.foundry_open = false;
                self.char_studio.wardrobe_open = false;
                self.fx_studio.fx_modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.rig_studio.modal_open = true;
            }
            StudioOverlayMsg::CloseRigStudio => {
                self.rig_studio.modal_open = false;
            }
            StudioOverlayMsg::RigSelectBone(idx) => {
                self.rig_studio.select_bone(idx);
            }
            StudioOverlayMsg::RigSetTool(tool) => {
                self.rig_studio.tool = tool;
                if tool == RigTool::WeightPaint {
                    self.rig_studio.show_weights = true;
                }
            }
            StudioOverlayMsg::RigToggleWeights => {
                self.rig_studio.show_weights = !self.rig_studio.show_weights;
            }
            StudioOverlayMsg::RigRotateBone(delta) => {
                self.rig_studio.rotate_selected(delta);
            }
            StudioOverlayMsg::RigResizeBone(delta) => {
                self.rig_studio.resize_selected_length(delta);
            }
            StudioOverlayMsg::RigPaintWeightCenter => {
                self.rig_studio.paint_selected_center();
            }
            StudioOverlayMsg::RigResetPose => {
                self.rig_studio.reset_pose();
            }
            StudioOverlayMsg::RigSetSolver(solver) => {
                self.rig_studio.set_solver(solver);
            }
            StudioOverlayMsg::RigSetChain(key) => match key {
                "arm_r" => self.rig_studio.set_chain(vec![5, 6], [18.0, 10.0], "Arm R"),
                "arm_l" => self
                    .rig_studio
                    .set_chain(vec![3, 4], [-18.0, 10.0], "Arm L"),
                "spine_arm" => self
                    .rig_studio
                    .set_chain(vec![1, 5, 6], [16.0, 18.0], "Spine+Arm"),
                _ => self
                    .rig_studio
                    .set_chain(vec![9, 10], [8.0, -22.0], "Leg R"),
            },
            StudioOverlayMsg::RigNudgeIk(dx, dy) => {
                self.rig_studio.nudge_ik_target(dx, dy);
            }
            StudioOverlayMsg::RigSolveIk => {
                self.rig_studio.solve_ik_now();
            }
            StudioOverlayMsg::RigRecordKeyframe => {
                self.rig_studio.record_keyframe();
            }
            StudioOverlayMsg::RigTogglePlay => {
                self.rig_studio.playing_clip = !self.rig_studio.playing_clip;
            }
            StudioOverlayMsg::RigStepClip => {
                self.rig_studio.step_clip(0.18);
            }
            StudioOverlayMsg::RigBakeToAnim => {
                let root = self.session.project.roots.root.clone();
                if let Err(err) = self.rig_studio.bake_to_anim(&root) {
                    self.rig_studio.status = format!("Bake failed: {err}");
                } else {
                    self.anim_studio = SpriteAnimStudioState::load_for_project(
                        &root,
                        &self.session.project.asset_files,
                    );
                    self.sync_anim_project_assets();
                    self.sync_rig_project_assets();
                }
            }
            StudioOverlayMsg::SaveRigStudio => {
                let root = self.session.project.roots.root.clone();
                if let Err(err) = self.rig_studio.save_all(&root) {
                    self.rig_studio.status = format!("Rig save failed: {err}");
                } else {
                    self.sync_rig_project_assets();
                }
            }
            StudioOverlayMsg::OpenFxStudio => {
                self.overlay_ui.studios_menu_open = false;
                self.overlay_ui.settings_open = false;
                self.export_modal.open = false;
                self.tilemap.tileset_modal_open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.foundry_open = false;
                self.char_studio.wardrobe_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.fx_studio.fx_modal_open = true;
            }
            StudioOverlayMsg::CloseFxStudio => {
                self.fx_studio.fx_modal_open = false;
            }
            StudioOverlayMsg::FxSetPreset(preset) => {
                self.fx_studio.set_preset(preset);
            }
            StudioOverlayMsg::FxSetTimeOfDay(t) => {
                self.fx_studio.set_time_of_day(t);
            }
            StudioOverlayMsg::FxToggleAmbient => {
                self.fx_studio.fx_doc.ambient_enabled = !self.fx_studio.fx_doc.ambient_enabled;
                self.fx_studio.status = format!(
                    "Ambient {}",
                    if self.fx_studio.fx_doc.ambient_enabled {
                        "ON"
                    } else {
                        "OFF"
                    }
                );
            }
            StudioOverlayMsg::FxToggleDayNightAuto => {
                self.fx_studio.fx_doc.day_night_auto = !self.fx_studio.fx_doc.day_night_auto;
                self.fx_studio.status = format!(
                    "Day/Night cycle {}",
                    if self.fx_studio.fx_doc.day_night_auto {
                        "AUTO"
                    } else {
                        "MANUAL"
                    }
                );
            }
            StudioOverlayMsg::FxAddTorch => {
                self.fx_studio.add_torch_light();
            }
            StudioOverlayMsg::FxClearExtraLights => {
                self.fx_studio.clear_extra_lights();
            }
            StudioOverlayMsg::FxStepPreview => {
                for _ in 0..8 {
                    self.fx_studio.step_preview(1.0 / 30.0);
                }
            }
            StudioOverlayMsg::SaveFxStudio => {
                let root = self.session.project.roots.root.clone();
                match self.fx_studio.save_fx(&root) {
                    Ok(_) => self.sync_fx_input_assets(),
                    Err(err) => self.fx_studio.status = format!("FX save failed: {err}"),
                }
            }
            StudioOverlayMsg::OpenGameplay3dStudio => {
                self.overlay_ui.studios_menu_open = false;
                self.overlay_ui.settings_open = false;
                self.export_modal.open = false;
                self.tilemap.tileset_modal_open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.foundry_open = false;
                self.char_studio.wardrobe_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.fx_modal_open = false;
                self.fx_studio.input_modal_open = false;
                self.gameplay3d_studio.modal_open = true;
            }
            StudioOverlayMsg::CloseGameplay3dStudio => {
                self.gameplay3d_studio.modal_open = false;
            }
            StudioOverlayMsg::Gameplay3dAddCrystal => {
                self.gameplay3d_studio.add_crystal();
            }
            StudioOverlayMsg::Gameplay3dRemoveCrystal => {
                self.gameplay3d_studio.remove_last_crystal();
            }
            StudioOverlayMsg::Gameplay3dSetAtmosphere(preset) => {
                self.gameplay3d_studio.set_atmosphere(preset);
                self.play_3d_atmosphere = Some(preset);
            }
            StudioOverlayMsg::Gameplay3dCycleMaxHp => {
                self.gameplay3d_studio.cycle_max_hp();
            }
            StudioOverlayMsg::Gameplay3dAdjustHazardSpeed(delta) => {
                self.gameplay3d_studio.adjust_hazard_speed(delta);
            }
            StudioOverlayMsg::SaveGameplay3dStudio => {
                let root = self.session.project.roots.root.clone();
                match self.gameplay3d_studio.save_to_project(&root) {
                    Ok(_) => {
                        self.play_3d_atmosphere = Some(self.gameplay3d_studio.doc.atmosphere);
                        if let Ok(bytes) = std::fs::read(root.join(DEFAULT_GAMEPLAY3D_REL)) {
                            self.cache_saved_asset(DEFAULT_GAMEPLAY3D_REL.to_string(), bytes);
                        }
                    }
                    Err(err) => {
                        self.gameplay3d_studio.status = format!("Save failed: {err}");
                    }
                }
            }
            StudioOverlayMsg::OpenInputMapStudio => {
                self.overlay_ui.studios_menu_open = false;
                self.overlay_ui.settings_open = false;
                self.export_modal.open = false;
                self.tilemap.tileset_modal_open = false;
                self.anim_studio.modal_open = false;
                self.char_studio.foundry_open = false;
                self.char_studio.wardrobe_open = false;
                self.rig_studio.modal_open = false;
                self.fx_studio.fx_modal_open = false;
                self.gameplay3d_studio.modal_open = false;
                self.fx_studio.input_modal_open = true;
            }
            StudioOverlayMsg::CloseInputMapStudio => {
                self.fx_studio.input_modal_open = false;
            }
            StudioOverlayMsg::InputSelectAction(action) => {
                self.fx_studio.selected_action = action;
            }
            StudioOverlayMsg::InputRebindTextChanged(val) => {
                self.fx_studio.rebind_key_input = val;
            }
            StudioOverlayMsg::InputApplyRebind => {
                let key = self.fx_studio.rebind_key_input.clone();
                self.fx_studio.rebind_selected_action(&key);
                self.input_state
                    .reload_map(self.fx_studio.input_doc.clone());
            }
            StudioOverlayMsg::AudioToggleMute => {
                self.fx_studio.audio_doc.master_muted = !self.fx_studio.audio_doc.master_muted;
                if self.audio.is_muted() != self.fx_studio.audio_doc.master_muted {
                    self.audio.toggle_mute();
                }
                self.fx_studio.status = if self.fx_studio.audio_doc.master_muted {
                    "Audio muted".to_string()
                } else {
                    "Audio active".to_string()
                };
            }
            StudioOverlayMsg::AudioTestEvent(ev) => {
                self.trigger_audio_event(&ev);
                self.fx_studio.status = format!("Triggered SFX event: {ev}");
            }
            StudioOverlayMsg::SaveInputAudioStudio => {
                let root = self.session.project.roots.root.clone();
                match self.fx_studio.save_input_and_audio(&root) {
                    Ok(_) => {
                        self.sync_fx_input_assets();
                        self.input_state
                            .reload_map(self.fx_studio.input_doc.clone());
                    }
                    Err(err) => self.fx_studio.status = format!("Input save failed: {err}"),
                }
            }
            StudioOverlayMsg::TogglePlayDebug => {
                self.play_debug.enabled = !self.play_debug.enabled;
                self.play_debug.push_event(if self.play_debug.enabled {
                    "debug_overlay:ON"
                } else {
                    "debug_overlay:OFF"
                });
            }
        }
        self.sync_surfaces();
        Ok(())
    }

    fn resolve_provider(&self) -> Result<Arc<dyn AgentPort>, String> {
        if let Some(p) = &self.provider_override {
            return Ok(Arc::clone(p));
        }
        if !self.settings.prefer_remote_provider {
            return Err(crate::settings::REMOTE_AI_OFF.into());
        }
        crate::settings::resolve_remote_provider(&self.settings)
    }

    fn restore_selection_after_edit(&mut self) {
        if let Some(key) = self.last_selected_key.clone() {
            if self.session.project.source_index.get(&key).is_some() {
                let decl = key.instance_path.last().cloned().unwrap_or_else(|| {
                    if key.decl.is_empty() {
                        "App".to_string()
                    } else {
                        key.decl.clone()
                    }
                });
                let sel = forge_runtime::Selection {
                    project_id: self.session.project.revision.project_id.clone(),
                    revision_seq: self.session.project.revision.seq,
                    session_id: self.session.live.session_id,
                    frame_seq: 0,
                    instance_path: vec![decl],
                    source_key: Some(key),
                    is_readonly: false,
                    readonly_reason: None,
                };
                self.session.inspector = Some(self.session.build_inspector(&sel));
                self.session.selection = Some(sel);
            } else {
                self.clear_selection();
            }
        }
        self.authoring.force_refresh_inspector_drafts(&self.session);
    }

    pub fn perform_undo(&mut self) -> Result<bool, ForgeAppError> {
        if self.session.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let ok = if self.session.live_edit.is_some() {
            match self.session.undo_live() {
                Ok(_) => true,
                Err(ForgeAppError::Project(_)) => false,
                Err(_) => {
                    if let Some(le) = self.session.live_edit.take() {
                        le.close();
                    }
                    match self.session.undo() {
                        Ok(_) => {
                            let mut allowlist = PreservationAllowlist::default_app_and_game();
                            allowlist
                                .allowed_fields
                                .extend(["count".to_string(), "score".to_string()]);
                            let _ = self.session.enable_live_editing(allowlist, false);
                            true
                        }
                        Err(ForgeAppError::Project(_)) => false,
                        Err(e) => return Err(e),
                    }
                }
            }
        } else {
            match self.session.undo() {
                Ok(_) => true,
                Err(ForgeAppError::Project(_)) => false,
                Err(e) => return Err(e),
            }
        };
        if ok {
            if !self.workbench.editor_dirty {
                self.workbench.editor_error = None;
                self.workbench.diagnostics.clear();
            }
            self.restore_selection_after_edit();
        }
        Ok(ok)
    }

    pub fn perform_redo(&mut self) -> Result<bool, ForgeAppError> {
        if self.session.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let ok = if self.session.live_edit.is_some() {
            match self.session.redo_live() {
                Ok(_) => true,
                Err(ForgeAppError::Project(_)) => false,
                Err(_) => {
                    if let Some(le) = self.session.live_edit.take() {
                        le.close();
                    }
                    match self.session.redo() {
                        Ok(_) => {
                            let mut allowlist = PreservationAllowlist::default_app_and_game();
                            allowlist
                                .allowed_fields
                                .extend(["count".to_string(), "score".to_string()]);
                            let _ = self.session.enable_live_editing(allowlist, false);
                            true
                        }
                        Err(ForgeAppError::Project(_)) => false,
                        Err(e) => return Err(e),
                    }
                }
            }
        } else {
            match self.session.redo() {
                Ok(_) => true,
                Err(ForgeAppError::Project(_)) => false,
                Err(e) => return Err(e),
            }
        };
        if ok {
            self.restore_selection_after_edit();
        }
        Ok(ok)
    }

    fn apply_inspector_field(&mut self, idx: usize) -> Result<(), ForgeAppError> {
        if self.session.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let Some(field) = self.authoring.fields.get_mut(idx) else {
            return Ok(());
        };
        if !field.editable {
            field.error = Some("Selected field is read-only.".into());
            return Ok(());
        }
        field.error = None;
        if field.draft == field.value_text {
            return Ok(());
        }
        let kind = match field.edit_kind(&self.session.project) {
            Ok(kind) => kind,
            Err(reason) => {
                field.error = Some(reason.into());
                return Ok(());
            }
        };
        self.last_selected_key = self
            .session
            .selection
            .as_ref()
            .and_then(|s| s.source_key.clone())
            .or_else(|| Some(field.key.clone()));
        let token = format!("inspector-{}-r{}", idx, self.session.project.revision.seq);
        self.session.prepare_and_preview(EditIntent {
            base_revision: self.session.project.revision.clone(),
            target: field.key.clone(),
            kind,
            commit_token: token,
        })?;
        // Scene previews use the AGE session and its verified instance data.
        if self.session.live.profile != ProjectProfileKind::UiWidget {
            self.session.accept_preview(None)?;
            self.restore_selection_after_edit();
            return Ok(());
        }
        let label = field.label.clone();
        match self.session.accept_preview_live(None)? {
            LiveAcceptOutcome::Swapped { .. } => {
                self.restore_selection_after_edit();
                self.authoring.ai_status = format!("Applied `{label}` cleanly.");
            }
            LiveAcceptOutcome::NeedsResetConfirmation { reset_scope, .. } => {
                self.authoring.ai_status = format!(
                    "Incompatible schema reset confirmation required ({})",
                    reset_scope.join(", ")
                );
            }
        }
        Ok(())
    }

    fn editable_ai_target(&self) -> Option<SourceKey> {
        let sel = self.session.selection.as_ref()?;
        let key = sel.source_key.as_ref()?;
        let entry = self.session.project.source_index.get(key)?;
        (!sel.is_readonly
            && entry.readonly_reason.is_none()
            && sel.revision_seq == self.session.project.revision.seq
            && sel.project_id == self.session.project.revision.project_id
            && sel.session_id == self.session.live.session_id)
            .then(|| key.clone())
    }

    fn ask_ai_from_bar(&mut self) {
        let prompt = self.authoring.ai_prompt.trim().to_string();
        if prompt.is_empty() {
            self.authoring.ai_status = "Enter a prompt before asking AI.".into();
            return;
        }
        let targets = self.editable_ai_target().map(|key| vec![key.canonical()]);
        let kind = match self.authoring.ai_scope_tier {
            ScopeTier::SingleInstance if self.session.selection.is_none() => "project",
            ScopeTier::SingleInstance => "single",
            ScopeTier::Collection => "collection",
            ScopeTier::GeneratorRule => "generator",
        };
        self.request_scoped_ai(prompt, kind, targets.unwrap_or_default(), None);
    }

    pub fn request_scoped_ai(
        &mut self,
        prompt: String,
        scope_kind: &str,
        targets: Vec<String>,
        rule_summary: Option<String>,
    ) {
        if self
            .diagnostic_fix
            .as_ref()
            .is_some_and(|fix| fix.job_id.is_none())
        {
            self.diagnostic_fix = None;
        }
        self.authoring.scope_modal = None;
        self.pending_scope_revision = None;
        if self.session.dispatcher.mode == InteractionMode::Play {
            self.authoring.ai_status = "AI authoring is disabled in Play mode.".into();
            return;
        }
        self.overlay_ui.ai_open = true;
        if self.provider_override.is_none() && !self.settings.prefer_remote_provider {
            self.authoring.ai_status = crate::settings::REMOTE_AI_OFF.into();
            return;
        }
        let mut keys = Vec::new();
        for target in &targets {
            let mut entries = self
                .session
                .project
                .source_index
                .entries
                .iter()
                .filter(|e| {
                    e.key.canonical() == *target
                        || (e.key.decl == *target
                            && matches!(e.kind, SourceEntryKind::ComponentDecl { .. }))
                });
            let (Some(entry), None) = (entries.next(), entries.next()) else {
                self.authoring.ai_status = format!("Select a unique target for `{target}`.");
                return;
            };
            if entry.readonly_reason.is_some() {
                self.authoring.ai_status = format!("Target `{target}` is read-only.");
                return;
            }
            if !keys.contains(&entry.key) {
                keys.push(entry.key.clone());
            }
        }
        let project = &self.session.project;
        let preview = match (scope_kind, keys.as_slice()) {
            ("single", [key]) => {
                self.submit_ai_request(TargetScope::SingleInstance { key: key.clone() }, prompt);
                return;
            }
            ("collection", [_, ..]) => {
                ScopeCoordinator::preview_collection(project, keys.clone(), false)
            }
            ("generator", [key]) => ScopeCoordinator::preview_generator_rule(
                project,
                key.clone(),
                rule_summary.unwrap_or_else(|| "Update instances of this rule".into()),
                false,
            ),
            ("project", []) => {
                let target_scope = TargetScope::ProjectWide { confirmed: false };
                let paths = match forge_agent::context_paths(project, &target_scope) {
                    Ok(paths) => paths,
                    Err(err) => {
                        self.authoring.ai_status = err.to_string();
                        return;
                    }
                };
                Ok(forge_app::ScopePreview {
                    tier: self.authoring.ai_scope_tier,
                    description: "Allow AI to propose changes across this project?".into(),
                    requires_confirmation: true,
                    affected_files: paths.into_iter().collect(),
                    affected_keys: Vec::new(),
                    rule_summary: Some(
                        "The prompt and listed files will be sent. Live app data is excluded."
                            .into(),
                    ),
                    target_scope,
                })
            }
            _ => {
                self.authoring.ai_status =
                    "Select a valid editable target before asking AI.".into();
                return;
            }
        };
        match preview {
            Ok(preview) => {
                let single_fallback_key =
                    self.editable_ai_target().filter(|key| keys.contains(key));
                self.pending_scope_revision = Some(project.revision.clone());
                self.authoring.scope_modal = Some(PendingScopeModal {
                    prompt,
                    preview,
                    single_fallback_key,
                });
                self.authoring.ai_status = "Review the scope before sending your request.".into();
            }
            Err(e) => self.authoring.ai_status = format!("Scope error: {e}"),
        }
    }

    fn take_current_scope(&mut self) -> Option<PendingScopeModal> {
        let modal = self.authoring.scope_modal.take()?;
        if self.pending_scope_revision.take().as_ref() != Some(&self.session.project.revision) {
            self.authoring.ai_status = "Project changed. Review the scope again.".into();
            return None;
        }
        Some(modal)
    }

    fn confirm_scope_modal(&mut self) {
        let Some(modal) = self.take_current_scope() else {
            return;
        };
        let confirmed_scope = match modal.preview.target_scope {
            TargetScope::ExplicitCollection { keys, .. } => TargetScope::ExplicitCollection {
                keys,
                confirmed: true,
            },
            TargetScope::GeneratorRule {
                rule_key,
                affected_summary,
                ..
            } => TargetScope::GeneratorRule {
                rule_key,
                affected_summary,
                confirmed: true,
            },
            TargetScope::ProjectWide { .. } => TargetScope::ProjectWide { confirmed: true },
            other => other,
        };
        self.submit_ai_request(confirmed_scope, modal.prompt);
        if self.authoring.ai_in_flight {
            if let Some(fix) = self
                .diagnostic_fix
                .as_mut()
                .filter(|fix| fix.job_id.is_none())
            {
                fix.job_id.clone_from(&self.authoring.active_job_id);
            }
        }
    }

    fn fallback_single_scope_modal(&mut self) {
        let Some(modal) = self.take_current_scope() else {
            return;
        };
        if let Some(k) = modal.single_fallback_key {
            self.submit_ai_request(TargetScope::SingleInstance { key: k }, modal.prompt);
        } else {
            self.authoring.ai_status = "No single-instance target available for fallback.".into();
        }
    }

    pub fn poll_background_jobs(&mut self) -> usize {
        let events = self.jobs.poll();
        let count = events.len();
        for ev in events {
            match ev {
                JobEvent::Progress(p) => match p.kind {
                    BackgroundJobKind::AiProposal => {
                        if self.authoring.active_job_id.as_deref() == Some(p.job_id.as_str()) {
                            self.authoring.ai_in_flight = true;
                            self.authoring.ai_stage = p.stage.clone();
                            self.authoring.ai_stream_chars = p.stream_chars;
                            self.authoring.ai_stream_preview = p.preview_text;
                            self.authoring.ai_status = format!(
                                "AI `{}`: {} ({} chars)",
                                p.job_id, p.stage, p.stream_chars
                            );
                        }
                    }
                    BackgroundJobKind::BuildStandaloneBundle => {
                        self.export_modal.in_flight = true;
                        self.export_modal.job_stage = p.stage.clone();
                        self.export_modal.status = format!("Export `{}`: {}", p.job_id, p.stage);
                    }
                    BackgroundJobKind::CreatePrototypeTrial => {}
                },
                JobEvent::AiProposalFinished(payload) => {
                    let crate::jobs::AiProposalFinished {
                        job_id,
                        submitted_revision_seq,
                        provider_name,
                        record,
                        ctx,
                        cancel,
                        reply,
                        stream_events,
                    } = *payload;
                    let is_current =
                        self.authoring.active_job_id.as_deref() == Some(job_id.as_str());
                    if !is_current
                        || cancel.is_cancelled()
                        || submitted_revision_seq != self.session.project.revision.seq
                    {
                        if is_current {
                            self.authoring.ai_in_flight = false;
                            self.authoring.ai_stage.clear();
                            if self.session.project.revision.seq != submitted_revision_seq {
                                self.authoring.ai_status = format!(
                                    "Discarded stale AI result `{job_id}` (project moved to r{}).",
                                    self.session.project.revision.seq
                                );
                            }
                        }
                        continue;
                    }
                    self.authoring.ai_in_flight = false;
                    self.authoring.ai_stage.clear();
                    match self.orchestrator.stage_provider_reply(
                        &self.session.project,
                        &self.session.registry,
                        record,
                        &ctx,
                        &cancel,
                        &provider_name,
                        reply,
                        stream_events,
                    ) {
                        Ok(sub) => match sub.state {
                            JobState::PreviewReady => {
                                if let Some(cand) =
                                    self.orchestrator.active_candidates.get(&sub.job_id)
                                {
                                    let diffs = build_changeset_diffs(
                                        &self.session.project,
                                        &cand.changeset,
                                    );
                                    let affected_files = Self::changed_paths(&cand.changeset);
                                    self.authoring.pending_proposal = Some(PendingAiProposal {
                                        job_id: sub.job_id.clone(),
                                        prompt: self.orchestrator.jobs[&sub.job_id].prompt.clone(),
                                        explanation: cand.proposal.explanation.clone(),
                                        affected_files,
                                        diffs,
                                    });
                                    self.authoring.ai_status = format!(
                                        "Preview ready (`{}`): inspect diff and Accept or Reject.",
                                        sub.job_id
                                    );
                                }
                            }
                            JobState::NeedsClarification(q) => {
                                self.authoring.ai_status =
                                    format!("Clarification needed: {}", q.prompt);
                            }
                            other => {
                                self.authoring.ai_status =
                                    format!("Job `{}` state: {other:?}", sub.job_id);
                            }
                        },
                        Err(forge_agent::AgentError::Cancelled(_)) => {
                            self.authoring.ai_status = "Cancelled AI draft.".into();
                        }
                        Err(e) => {
                            self.authoring.ai_status =
                                format!("AI preview failed (prompt kept for retry): {e}");
                        }
                    }
                }
                JobEvent::BundleFinished {
                    bundle_root,
                    result,
                    ..
                } => {
                    let _ = self.export_modal.apply_bundle_result(bundle_root, *result);
                }
                JobEvent::Cancelled { kind, job_id } => match kind {
                    BackgroundJobKind::AiProposal => {
                        if self.authoring.active_job_id.as_deref() != Some(job_id.as_str()) {
                            continue;
                        }
                        self.authoring.active_job_id = None;
                        self.authoring.ai_in_flight = false;
                        self.authoring.ai_stage.clear();
                        self.authoring.ai_status = "Cancelled AI draft.".into();
                    }
                    BackgroundJobKind::BuildStandaloneBundle => {
                        self.export_modal.in_flight = false;
                        self.export_modal.job_stage.clear();
                        self.export_modal.status = "Export cancelled.".into();
                    }
                    BackgroundJobKind::CreatePrototypeTrial => {}
                },
                JobEvent::PrototypeTrialFinished { .. } => {}
            }
        }
        if count > 0 {
            self.sync_surfaces();
        }
        count
    }

    pub fn wait_background_jobs(&mut self, timeout: Duration) {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            self.poll_background_jobs();
            if !self.jobs.has_active() || std::time::Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.poll_background_jobs();
    }

    fn start_export_bundle_async(&mut self) {
        if self.export_modal.in_flight {
            return;
        }
        if let Err(error) = self.prepare_current_product() {
            self.export_modal.status =
                format!("Export stopped. Could not save current project: {error}");
            self.export_modal.last_error = Some(error);
            self.export_modal.last_verify_status = None;
            return;
        }
        self.export_modal.last_error = None;
        match self.export_modal.prepare_bundle_request(&self.session) {
            Ok((req, stage_dir)) => {
                self.export_modal.in_flight = true;
                self.export_modal.job_stage = "Queued".into();
                self.export_modal.status = "Building standalone bundle in background...".into();
                self.jobs.spawn_bundle_export(req, stage_dir);
            }
            Err(reason) => {
                self.export_modal.in_flight = false;
                self.export_modal.job_stage.clear();
                self.export_modal.last_error = Some(reason.clone());
                self.export_modal.status = format!("Blocked / failed: {reason}");
            }
        }
    }

    fn cancel_export_bundle(&mut self) {
        if self.export_modal.in_flight {
            self.jobs
                .cancel_kind(BackgroundJobKind::BuildStandaloneBundle);
            self.export_modal.status = "Cancelling export…".into();
        }
    }

    pub fn ask_ai_fix_diagnostics(&mut self) {
        if self.session.dispatcher.mode == InteractionMode::Play {
            self.authoring.ai_status = "AI authoring is disabled in Play mode.".into();
            return;
        }
        if self.workbench.diagnostics.is_empty() {
            self.authoring.ai_status = "No compiler diagnostics to fix.".into();
            return;
        }
        let primary = self.workbench.diagnostics[0].clone();
        let diag_summary: Vec<String> = self
            .workbench
            .diagnostics
            .iter()
            .take(4)
            .map(|d| {
                format!(
                    "{}:{}:{}: [{}] {}",
                    d.rel_path, d.line, d.col, d.code, d.message
                )
            })
            .collect();
        let prompt = format!(
            "Fix diagnostic errors in `{}` ({}):\n\n{}",
            primary.rel_path,
            diag_summary.join("; "),
            self.workbench.editor_buffer
        );
        self.request_scoped_ai(prompt, "project", Vec::new(), None);
        if self.authoring.scope_modal.is_some() {
            self.diagnostic_fix = Some(DiagnosticFix {
                job_id: None,
                path: primary.rel_path,
                draft_hash: forge_project::model::sha256_hex(
                    self.workbench.editor_buffer.as_bytes(),
                ),
            });
        }
    }

    pub fn submit_ai_request(&mut self, scope: TargetScope, prompt: String) {
        if self.session.dispatcher.mode == InteractionMode::Play {
            self.authoring.ai_status = "AI authoring is disabled in Play mode.".into();
            return;
        }
        if let Some(pending) = &self.authoring.pending_proposal {
            self.authoring.ai_status =
                format!("Accept or reject proposal `{}` first.", pending.job_id);
            return;
        }
        let provider = match self.resolve_provider() {
            Ok(p) => p,
            Err(msg) => {
                self.authoring.ai_status = msg;
                return;
            }
        };
        let prefs = self
            .memory_store
            .as_ref()
            .map(|m| m.valid_preferences_for_context(&self.session.project))
            .unwrap_or_default();
        let sel = self.session.selection.clone().filter(|sel| match &scope {
            TargetScope::SingleInstance { key } => sel.source_key.as_ref() == Some(key),
            TargetScope::ExplicitCollection { keys, .. } => {
                sel.source_key.as_ref().is_some_and(|k| keys.contains(k))
            }
            TargetScope::GeneratorRule { rule_key, .. } => {
                sel.source_key.as_ref() == Some(rule_key)
            }
            _ => false,
        });
        if self.authoring.ai_in_flight {
            self.cancel_ai();
        }
        match self.orchestrator.prepare_async_prompt(
            &self.session.project,
            "studio",
            sel,
            scope,
            &prompt,
            prefs,
        ) {
            Ok(AsyncJobPreparation::Immediate(sub)) => {
                self.authoring.active_job_id = Some(sub.job_id.clone());
                if let JobState::NeedsClarification(q) = sub.state {
                    self.authoring.ai_status = format!("Clarification needed: {}", q.prompt);
                } else {
                    self.authoring.ai_status =
                        format!("Job `{}` state: {:?}", sub.job_id, sub.state);
                }
            }
            Ok(AsyncJobPreparation::Ready {
                job_id,
                ctx,
                record,
                cancel,
                prompt,
            }) => {
                self.authoring.pending_proposal = None;
                self.authoring.active_job_id = Some(job_id.clone());
                self.authoring.ai_in_flight = true;
                self.authoring.ai_stage = "Queued".into();
                self.authoring.ai_stream_chars = 0;
                self.authoring.ai_stream_preview.clear();
                self.authoring.ai_status =
                    format!("Running AI request `{job_id}` in background...");
                let rev_seq = self.session.project.revision.seq;
                let project_root = self.session.project.roots.root.clone();
                let current_files = self.session.project.source_files.clone();
                let base_revision = self.session.project.revision.clone();
                let policy = self.orchestrator.policy.clone();
                let max_repairs = self.orchestrator.max_repair_attempts;
                self.jobs.spawn_ai_proposal(
                    job_id,
                    rev_seq,
                    provider,
                    *record,
                    *ctx,
                    prompt,
                    cancel,
                    project_root,
                    current_files,
                    base_revision,
                    policy,
                    max_repairs,
                );
            }
            Err(e) => {
                self.authoring.ai_in_flight = false;
                self.authoring.ai_stage.clear();
                self.authoring.ai_status = format!("AI preview failed: {e}");
            }
        }
    }

    fn changed_paths(changeset: &forge_project::Changeset) -> Vec<String> {
        changeset
            .edits
            .iter()
            .map(|edit| edit.rel_path.clone())
            .chain(changeset.assets.iter().map(|asset| asset.rel_path.clone()))
            .collect()
    }

    // Run only after the changeset has been committed, including when the
    // user had to confirm an incompatible schema first.
    fn finish_ai_proposal(&mut self, job_id: &str, paths: &[String]) -> Result<(), ForgeAppError> {
        let root = &self.session.project.roots.root;
        if paths.iter().any(|p| p == DEFAULT_APP_DATA_REL) {
            (self.app_data, self.app_checkpoint) =
                forge_runtime::app_data::AppDataCheckpoint::load_for_app(
                    &root.join(DEFAULT_APP_DATA_REL),
                    None,
                )
                .map_err(ForgeAppError::AssetWorkbench)?;
        }
        if paths
            .iter()
            .any(|p| p.contains("tilemap") || p.contains("tileset"))
        {
            self.tilemap = TileMapEditorState::load_for_project(root);
        }
        if paths
            .iter()
            .any(|p| p.contains("fx2d") || p.contains("inputmap") || p.contains("sfx"))
        {
            self.fx_studio = FxInputStudioState::load_for_project(root);
        }
        if paths.iter().any(|p| p.contains("gameplay2d")) {
            self.gameplay_doc = load_gameplay2d_doc(root);
        }
        if paths.iter().any(|p| p.contains("gameplay3d")) {
            self.gameplay3d_studio = Gameplay3dStudioState::load_for_project(root);
            self.play_3d_atmosphere = Some(self.gameplay3d_studio.doc.atmosphere);
            if self.session.dispatcher.mode == InteractionMode::Play {
                self.play_gameplay_3d = Some(Gameplay3dRuntime::from_doc(
                    self.gameplay3d_studio.doc.clone(),
                ));
            }
        }
        // A general AI proposal must not discard an unrelated or newer draft.
        if self.diagnostic_fix.as_ref().is_some_and(|fix| {
            fix.job_id.as_deref() == Some(job_id)
                && paths.contains(&fix.path)
                && self.workbench.editor_rel_path.as_ref() == Some(&fix.path)
                && fix.draft_hash
                    == forge_project::model::sha256_hex(self.workbench.editor_buffer.as_bytes())
        }) {
            self.workbench.revert_editor(&self.session.project);
            self.workbench.diagnostics.clear();
            self.workbench.editor_status = "Applied diagnostic fix.".into();
        }
        self.authoring.ai_status = format!("Accepted proposal `{job_id}` cleanly.");
        Ok(())
    }

    fn accept_ai_proposal(&mut self) -> Result<(), ForgeAppError> {
        let Some(prop) = self.authoring.pending_proposal.take() else {
            return Ok(());
        };
        let outcome =
            self.session
                .accept_agent_job_live(&mut self.orchestrator, &prop.job_id, None)?;
        self.authoring.active_job_id = None;
        match outcome {
            LiveAcceptOutcome::Swapped { .. } => {
                self.finish_ai_proposal(&prop.job_id, &prop.affected_files)?;
                self.restore_selection_after_edit();
            }
            LiveAcceptOutcome::NeedsResetConfirmation { reset_scope, .. } => {
                self.authoring.ai_status = format!(
                    "Proposal `{}` requires reset confirmation ({})",
                    prop.job_id,
                    reset_scope.join(", ")
                );
            }
        }
        Ok(())
    }

    fn reject_ai_proposal(&mut self) {
        if let Some(prop) = self.authoring.pending_proposal.take() {
            let _ = self
                .orchestrator
                .reject_job(&self.session.project.roots.root, &prop.job_id);
            self.authoring.active_job_id = None;
            self.authoring.ai_status =
                format!("Rejected proposal `{}`; project unchanged.", prop.job_id);
        }
    }

    fn cancel_ai(&mut self) {
        let _ = self.jobs.cancel_kind(BackgroundJobKind::AiProposal);
        if let Some(prop) = self.authoring.pending_proposal.take() {
            let _ = self
                .orchestrator
                .cancel_job(&self.session.project.roots.root, &prop.job_id);
        } else if let Some(jid) = self.authoring.active_job_id.take() {
            let _ = self
                .orchestrator
                .cancel_job(&self.session.project.roots.root, &jid);
        }
        self.authoring.active_job_id = None;
        self.authoring.ai_in_flight = false;
        self.authoring.ai_stage.clear();
        self.authoring.ai_stream_chars = 0;
        self.authoring.ai_stream_preview.clear();
        self.authoring.scope_modal = None;
        self.authoring.ai_status = "Cancelled AI draft.".into();
    }

    fn ensure_memory_store(&mut self) -> Option<&ProjectMemoryStore> {
        if self.memory_store.is_none() {
            if let Ok(store) = ProjectMemoryStore::open(&self.session.project) {
                self.memory_store = Some(store);
            }
        }
        self.memory_store.as_ref()
    }

    fn trigger_slot_action(&mut self, idx: usize, answer: Option<SlotAnswer>) {
        let Some(card) = self.authoring.slots.get(idx).cloned() else {
            return;
        };
        let provider = match self.resolve_provider() {
            Ok(p) => p,
            Err(msg) => {
                if let Some(c) = self.authoring.slots.get_mut(idx) {
                    c.status = msg;
                }
                return;
            }
        };
        self.ensure_memory_store();
        let Some(mem) = self.memory_store.as_ref() else {
            return;
        };
        let cancel = CancelToken::new();

        if let Some(ans) = answer {
            let Some(q) = card.question.clone() else {
                return;
            };
            match self.progressive.answer_question(
                &mut self.session,
                &q.question_id,
                ans,
                mem,
                provider.as_ref(),
                &cancel,
            ) {
                Ok(SlotAnswerOutcome::PreviewReady { job_id, .. }) => {
                    if let Some(c) = self.authoring.slots.get_mut(idx) {
                        c.question = None;
                        c.pending_job_id = Some(job_id.clone());
                        c.status = format!("Preview ready ({job_id})");
                    }
                }
                Ok(SlotAnswerOutcome::DeferredOrCancelled) => {
                    if let Some(c) = self.authoring.slots.get_mut(idx) {
                        c.question = None;
                        c.status = "Deferred later".into();
                    }
                }
                Err(e) => {
                    if let Some(c) = self.authoring.slots.get_mut(idx) {
                        c.status = format!("Slot error: {e}");
                    }
                }
            }
        } else {
            match self.progressive.trigger_slot(
                &mut self.session,
                card.slot,
                true,
                false,
                None,
                mem,
                provider.as_ref(),
                &cancel,
            ) {
                Ok(SlotTriggerOutcome::NeedsQuestion(q)) => {
                    if let Some(c) = self.authoring.slots.get_mut(idx) {
                        c.status = q.prompt.clone();
                        c.question = Some(*q);
                    }
                }
                Ok(SlotTriggerOutcome::PreviewReady { job_id, .. }) => {
                    if let Some(c) = self.authoring.slots.get_mut(idx) {
                        c.pending_job_id = Some(job_id.clone());
                        c.status = format!("Preview ready ({job_id})");
                    }
                }
                Ok(SlotTriggerOutcome::IgnoredBusinessRun) => {
                    if let Some(c) = self.authoring.slots.get_mut(idx) {
                        c.status = "Ignored (bound or non-Create mode)".into();
                    }
                }
                Err(e) => {
                    if let Some(c) = self.authoring.slots.get_mut(idx) {
                        c.status = format!("Slot error: {e}");
                    }
                }
            }
        }
    }

    fn accept_slot_proposal_action(&mut self, idx: usize) {
        let Some(job_id) = self
            .authoring
            .slots
            .get(idx)
            .and_then(|c| c.pending_job_id.clone())
        else {
            return;
        };
        match self
            .progressive
            .accept_slot_proposal(&mut self.session, &job_id, None)
        {
            Ok(rev) => {
                if let Some(c) = self.authoring.slots.get_mut(idx) {
                    c.pending_job_id = None;
                    c.bound = true;
                    c.status = format!("Applied r{}", rev.seq);
                }
                self.restore_selection_after_edit();
            }
            Err(e) => {
                if let Some(c) = self.authoring.slots.get_mut(idx) {
                    c.status = format!("Accept slot failed: {e}");
                }
            }
        }
    }

    /// Execute one deterministic script step through the real compositor surface bounds.
    pub fn execute_script_step(
        &mut self,
        step_idx: usize,
        action: &StudioScriptAction,
        overlay_surface: &mut IcedSurface,
    ) -> Result<ActionTrace, ForgeAppError> {
        let mode_before = StudioModeLabel::as_str(self.session.dispatcher.mode).to_string();
        let events_before = self.product_events_dispatched;
        let mut receiver = "rejected".to_string();
        let mut error = None;
        let kind_name;

        match action {
            StudioScriptAction::ClickOverlayButton { id } => {
                kind_name = format!("click_overlay_button:{id}");
                if self.session.dispatcher.mode == InteractionMode::Play {
                    error = Some("overlay is hidden in Play mode".to_string());
                } else if let Some(bounds) =
                    overlay_surface.widget_bounds(&self.overlay_ui, Id::from(id.clone()))
                {
                    let center = Point::new(
                        bounds.x + bounds.width * 0.5,
                        bounds.y + bounds.height * 0.5,
                    );
                    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
                    let release = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
                    let msgs = overlay_surface.frame(
                        &mut self.overlay_ui,
                        &[press, release],
                        overlay_surface.local_cursor(center),
                    );
                    if msgs.is_empty() {
                        if let Some(mapped) = button_id_to_msg(id) {
                            self.handle_overlay_msg(mapped)?;
                        }
                    } else {
                        self.apply_surface_messages()?;
                    }
                    receiver = "studio_overlay".to_string();
                } else if let Some(mapped) = button_id_to_msg(id) {
                    self.handle_overlay_msg(mapped)?;
                    receiver = "studio_overlay".to_string();
                } else {
                    error = Some(format!("unknown overlay control `{id}`"));
                }
                if error.is_none()
                    && matches!(
                        id.as_str(),
                        "ai-ask-btn"
                            | "scope-confirm-btn"
                            | "scope-fallback-single-btn"
                            | "export-build-btn"
                    )
                {
                    self.wait_background_jobs(Duration::from_secs(60));
                }
            }
            StudioScriptAction::ClickProduct {
                norm_x,
                norm_y,
                label,
                event_name,
            } => {
                kind_name = "click_product".to_string();
                let logical_pt = [
                    norm_x.clamp(0.0, 1.0) * self.width as f32,
                    norm_y.clamp(0.0, 1.0) * self.height as f32,
                ];
                let hit_overlay_first = self.overlay_drawn()
                    && StudioOverlayUi::overlay_widget_ids().iter().any(|wid| {
                        overlay_surface
                            .widget_bounds(&self.overlay_ui, Id::from((*wid).to_string()))
                            .map(|b| {
                                logical_pt[0] >= b.x
                                    && logical_pt[0] <= b.x + b.width
                                    && logical_pt[1] >= b.y
                                    && logical_pt[1] <= b.y + b.height
                            })
                            .unwrap_or(false)
                    });

                if hit_overlay_first {
                    receiver = "studio_overlay".to_string();
                } else {
                    match self.session.dispatcher.mode {
                        InteractionMode::Create | InteractionMode::Play => {
                            let triggered = if let Some(lbl) = label {
                                let ok = matches!(
                                    self.session.click_element_by_label(lbl, false),
                                    Ok(DispatchAction::ProductAction { .. })
                                );
                                if ok {
                                    if let Some(le) = self.session.live_edit.as_mut() {
                                        if let Some(ev) = self.product_ui.primary_event.clone() {
                                            let _ = le.dispatch_live(&ev, &[]);
                                        }
                                    }
                                }
                                ok
                            } else if let Some(ev) = event_name {
                                dispatch_product_both(&mut self.session, ev)
                            } else {
                                let evt = self
                                    .product_ui
                                    .primary_event
                                    .clone()
                                    .unwrap_or_else(|| "Interact".to_string());
                                dispatch_product_both(&mut self.session, &evt)
                            };
                            if triggered {
                                self.product_events_dispatched += 1;
                                receiver = "product".to_string();
                            } else {
                                error = Some("no matching product action".to_string());
                            }
                        }
                        InteractionMode::Edit => {
                            let dispatched = if let Some(lbl) = label {
                                self.session.click_element_by_label(lbl, false)?
                            } else {
                                self.session.click_at(logical_pt, false)?
                            };
                            if matches!(dispatched, DispatchAction::Selected { .. }) {
                                receiver = "studio_overlay".to_string();
                            } else {
                                error = Some("no selectable target at pointer".to_string());
                            }
                            self.last_selected_key = self
                                .session
                                .selection
                                .as_ref()
                                .and_then(|s| s.source_key.clone());
                        }
                    }
                }
            }
            StudioScriptAction::EditProperty {
                module,
                node,
                member,
                value,
                accept,
            } => {
                kind_name = format!("edit_property:{module}.{node}.{member}");
                if self.session.dispatcher.mode == InteractionMode::Play {
                    error = Some("edits are disabled in Play mode".to_string());
                } else {
                    let member_path: Vec<String> =
                        member.split('.').map(|s| s.to_string()).collect();
                    let target = SourceKey::new(
                        &self.session.project.revision.project_id,
                        module,
                        node,
                        vec![],
                        member_path,
                    );
                    let kind = if value.parse::<i64>().is_ok() || value.parse::<f64>().is_ok() {
                        EditKind::SetLiteralNumber(value.clone())
                    } else {
                        EditKind::SetLiteralString(value.clone())
                    };
                    let token = format!("studio-step-{step_idx}");
                    match self.session.prepare_and_preview(EditIntent {
                        base_revision: self.session.project.revision.clone(),
                        target,
                        kind,
                        commit_token: token,
                    }) {
                        Ok(_) => {
                            if *accept {
                                let _ = self.session.accept_preview_live(None)?;
                                self.restore_selection_after_edit();
                            }
                            receiver = "studio_overlay".to_string();
                        }
                        Err(e) => {
                            error = Some(e.to_string());
                        }
                    }
                }
            }
            StudioScriptAction::SetSelectedValue { value, accept } => {
                kind_name = "set_selected_value".to_string();
                if self.session.dispatcher.mode == InteractionMode::Play {
                    error = Some("edits are disabled in Play mode".to_string());
                } else {
                    let target_key = self.editable_ai_target();
                    if let Some(target) = target_key {
                        let kind = if value.parse::<i64>().is_ok() || value.parse::<f64>().is_ok() {
                            EditKind::SetLiteralNumber(value.clone())
                        } else {
                            EditKind::SetLiteralString(value.clone())
                        };
                        let token = format!("studio-sel-{step_idx}");
                        match self.session.prepare_and_preview(EditIntent {
                            base_revision: self.session.project.revision.clone(),
                            target,
                            kind,
                            commit_token: token,
                        }) {
                            Ok(_) => {
                                if *accept {
                                    let _ = self.session.accept_preview_live(None)?;
                                    self.restore_selection_after_edit();
                                }
                                receiver = "studio_overlay".to_string();
                            }
                            Err(e) => {
                                error = Some(e.to_string());
                            }
                        }
                    } else {
                        error = Some("no selected editable node".to_string());
                    }
                }
            }
            StudioScriptAction::HostEscape => {
                kind_name = "host_escape".to_string();
                if self.session.dispatcher.mode == InteractionMode::Play {
                    self.handle_overlay_msg(StudioOverlayMsg::SetMode(InteractionMode::Create))?;
                    receiver = "host_command".to_string();
                } else {
                    self.dismiss_active_modals();
                    receiver = "host_command".to_string();
                }
            }
            StudioScriptAction::SendKey { key, ctrl } => {
                kind_name = if *ctrl {
                    format!("send_key:Ctrl+{key}")
                } else {
                    format!("send_key:{key}")
                };
                if self.handle_toolkit_shortcut(key, *ctrl)? {
                    receiver = "host_command".to_string();
                } else if key.eq_ignore_ascii_case("F5") && !*ctrl {
                    let next_mode = if self.session.dispatcher.mode == InteractionMode::Play {
                        InteractionMode::Create
                    } else {
                        InteractionMode::Play
                    };
                    self.handle_overlay_msg(StudioOverlayMsg::SetMode(next_mode))?;
                    receiver = "host_command".to_string();
                } else if self.session.dispatcher.mode == InteractionMode::Play {
                    if key.eq_ignore_ascii_case("Escape") && !*ctrl {
                        self.handle_overlay_msg(StudioOverlayMsg::SetMode(
                            InteractionMode::Create,
                        ))?;
                        receiver = "host_command".to_string();
                    } else if key.eq_ignore_ascii_case("F3") && !*ctrl {
                        self.handle_overlay_msg(StudioOverlayMsg::TogglePlayDebug)?;
                        receiver = "studio_overlay".to_string();
                    } else {
                        self.product_keys_received.push(if *ctrl {
                            format!("Ctrl+{key}")
                        } else {
                            key.clone()
                        });
                        self.handle_play_key(key);
                        receiver = "product".to_string();
                    }
                } else if *ctrl && key.eq_ignore_ascii_case("z") {
                    if self.perform_undo()? {
                        receiver = "studio_overlay".to_string();
                    } else {
                        error = Some("nothing to undo".to_string());
                    }
                } else if *ctrl && key.eq_ignore_ascii_case("y") {
                    if self.perform_redo()? {
                        receiver = "studio_overlay".to_string();
                    } else {
                        error = Some("nothing to redo".to_string());
                    }
                } else if *ctrl && key.eq_ignore_ascii_case("s") {
                    self.handle_overlay_msg(StudioOverlayMsg::SourceEditorSave)?;
                    receiver = "studio_overlay".to_string();
                } else if key.eq_ignore_ascii_case("Escape") {
                    self.dismiss_active_modals();
                    receiver = "host_command".to_string();
                } else if key.eq_ignore_ascii_case("F3") {
                    self.handle_overlay_msg(StudioOverlayMsg::TogglePlayDebug)?;
                    receiver = "studio_overlay".to_string();
                } else {
                    receiver = "studio_overlay".to_string();
                }
            }
            StudioScriptAction::RequestScopedAi {
                prompt,
                scope_kind,
                targets,
                rule_summary,
            } => {
                kind_name = format!("request_scoped_ai:{scope_kind}");
                if self.session.dispatcher.mode == InteractionMode::Play {
                    error = Some("overlay is hidden in Play mode".to_string());
                } else {
                    self.request_scoped_ai(
                        prompt.clone(),
                        scope_kind,
                        targets.clone(),
                        rule_summary.clone(),
                    );
                    self.wait_background_jobs(Duration::from_secs(60));
                    receiver = "studio_overlay".to_string();
                }
            }
            StudioScriptAction::TypeInput { id, text } => {
                kind_name = format!("type_input:{id}");
                if self.session.dispatcher.mode == InteractionMode::Play {
                    error = Some("overlay is hidden in Play mode".to_string());
                } else if let Some(bounds) =
                    overlay_surface.widget_bounds(&self.overlay_ui, Id::from(id.clone()))
                {
                    let center = Point::new(
                        bounds.x + bounds.width * 0.5,
                        bounds.y + bounds.height * 0.5,
                    );
                    let mut evs = vec![
                        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                    ];
                    evs.extend(select_all_and_backspace_events_studio());
                    evs.extend(synthetic_char_key_events_studio(text));
                    overlay_surface.frame(
                        &mut self.overlay_ui,
                        &evs,
                        overlay_surface.local_cursor(center),
                    );
                    self.apply_surface_messages()?;
                    receiver = "studio_overlay".to_string();
                } else if id == "ai-prompt-input" {
                    self.authoring.ai_prompt = text.clone();
                    self.overlay_ui.authoring.ai_prompt = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "rename-module-input" {
                    self.workbench.rename_module = text.clone();
                    self.overlay_ui.workbench.rename_module = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "rename-old-input" {
                    self.workbench.rename_old = text.clone();
                    self.overlay_ui.workbench.rename_old = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "rename-new-input" {
                    self.workbench.rename_new = text.clone();
                    self.overlay_ui.workbench.rename_new = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "source-editor-input" {
                    if self.workbench.editor_rel_path.is_none() {
                        self.workbench.sync_from_project(&self.session.project);
                    }
                    self.workbench.set_editor_buffer(text.clone());
                    self.overlay_ui.workbench.set_editor_buffer(text.clone());
                    self.overlay_ui.source_editor = SourceEditorContent::with_text(text);
                    receiver = "studio_overlay".to_string();
                } else if id == "memory-new-input" {
                    self.workbench.memory_new_draft = text.clone();
                    self.overlay_ui.workbench.memory_new_draft = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if let Some(idx) = id
                    .strip_prefix("memory-edit-input-")
                    .and_then(|s| s.parse::<usize>().ok())
                {
                    if let Some(m) = self.workbench.memory_entries.get_mut(idx) {
                        m.draft = text.clone();
                    }
                    if let Some(m) = self.overlay_ui.workbench.memory_entries.get_mut(idx) {
                        m.draft = text.clone();
                    }
                    receiver = "studio_overlay".to_string();
                } else if id == "asset-source-input" {
                    self.workbench.asset_source_path = text.clone();
                    self.overlay_ui.workbench.asset_source_path = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "asset-relpath-input" {
                    self.workbench.asset_rel_path = text.clone();
                    self.overlay_ui.workbench.asset_rel_path = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "asset-license-input" {
                    self.workbench.asset_license = text.clone();
                    self.overlay_ui.workbench.asset_license = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "export-name-input" {
                    self.export_modal.product_name = text.clone();
                    self.overlay_ui.export_modal.product_name = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "export-dir-input" {
                    self.export_modal.output_dir = text.clone();
                    self.overlay_ui.export_modal.output_dir = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "anim-ai-prompt" {
                    self.anim_studio.ai_prompt = text.clone();
                    self.overlay_ui.anim_studio.ai_prompt = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "gear-gen-prompt" {
                    self.char_studio.gear_prompt = text.clone();
                    self.overlay_ui.char_studio.gear_prompt = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if id == "input-rebind-text" {
                    self.fx_studio.rebind_key_input = text.clone();
                    self.overlay_ui.fx_studio.rebind_key_input = text.clone();
                    receiver = "studio_overlay".to_string();
                } else if let Some(field) = id.strip_prefix("product-input-") {
                    self.product_ui
                        .input_drafts
                        .insert(field.to_string(), text.clone());
                    self.product_ui
                        .states
                        .insert(field.to_string(), text.clone());
                    self.app_data.set_str(field, text);
                    self.save_app_changes()?;
                    receiver = "product".to_string();
                } else if let Some(idx) = id
                    .strip_prefix("inspector-input-")
                    .and_then(|s| s.parse::<usize>().ok())
                {
                    if let Some(f) = self.authoring.fields.get_mut(idx) {
                        f.draft = text.clone();
                    }
                    if let Some(f) = self.overlay_ui.authoring.fields.get_mut(idx) {
                        f.draft = text.clone();
                    }
                    receiver = "studio_overlay".to_string();
                } else {
                    error = Some(format!("unknown workspace input `{id}`"));
                }
            }
            StudioScriptAction::PaintTileCell { cx, cy } => {
                kind_name = format!("paint_tile:{cx},{cy}");
                self.tilemap.apply_at(*cx, *cy);
                receiver = "tilemap_studio".to_string();
            }
            StudioScriptAction::StepPlay { frames, keys, dt } => {
                kind_name = format!("step_play:{frames}");
                if self.session.dispatcher.mode != InteractionMode::Play {
                    self.handle_overlay_msg(StudioOverlayMsg::SetMode(InteractionMode::Play))?;
                }
                let held: BTreeSet<String> = keys.iter().cloned().collect();
                let step_dt = if *dt > 0.0 { *dt } else { 1.0 / 60.0 };
                for _ in 0..(*frames).max(1) {
                    self.step_play_frame(step_dt, &held);
                }
                receiver = "product".to_string();
            }
            StudioScriptAction::StepAnimPreview { frames, dt } => {
                kind_name = format!("step_anim_preview:{frames}");
                let step_dt = if *dt > 0.0 { *dt } else { 1.0 / 60.0 };
                for _ in 0..(*frames).max(1) {
                    self.anim_studio.step_preview(step_dt);
                }
                receiver = "anim_studio".to_string();
            }
            StudioScriptAction::SetRigIkTarget { x, y } => {
                kind_name = format!("set_rig_ik:{x:.1},{y:.1}");
                self.rig_studio.set_ik_target(*x, *y);
                receiver = "rig_studio".to_string();
            }
            StudioScriptAction::PaintRigWeight { x, y } => {
                kind_name = format!("paint_rig_wt:{x:.1},{y:.1}");
                self.rig_studio.paint_at_selected_bone([*x, *y]);
                receiver = "rig_studio".to_string();
            }
            StudioScriptAction::TogglePlayDebug => {
                kind_name = "toggle_play_debug".to_string();
                self.handle_overlay_msg(StudioOverlayMsg::TogglePlayDebug)?;
                receiver = "studio_overlay".to_string();
            }
            StudioScriptAction::TickAppTimers { secs } => {
                kind_name = format!("tick_app_timers:{secs:.2}");
                let _ = self.tick_app_timers(*secs);
                receiver = "product".to_string();
            }
            StudioScriptAction::AppAction { command: action } => {
                kind_name = format!("app_action:{action}");
                if let Some(rest) = action.strip_prefix("@kv:set:") {
                    if let Some((k, v)) = rest.split_once('=') {
                        self.app_data.set_str(k.trim(), v.trim());
                        self.save_app_changes()?;
                        self.product_events_dispatched += 1;
                    }
                } else if self
                    .app_data
                    .dispatch_action(action, &mut self.product_ui.input_drafts)
                {
                    self.save_app_changes()?;
                    self.product_events_dispatched += 1;
                } else {
                    error = Some(format!("unhandled app_action `{action}`"));
                }
                receiver = "product".to_string();
            }
            StudioScriptAction::CapturePng { .. }
            | StudioScriptAction::OrbitCamera { .. }
            | StudioScriptAction::PanCamera { .. }
            | StudioScriptAction::ZoomCamera { .. }
            | StudioScriptAction::Pick3d { .. }
            | StudioScriptAction::ResizeViewport { .. }
            | StudioScriptAction::ClickLauncherButton { .. }
            | StudioScriptAction::ReturnHome => {
                kind_name = "host_shell_action".to_string();
                receiver = "compositor".to_string();
            }
        }

        self.sync_surfaces();
        Ok(ActionTrace {
            step: step_idx,
            kind: kind_name,
            receiver,
            overlay_drawn: self.overlay_drawn(),
            mode_before,
            mode_after: StudioModeLabel::as_str(self.session.dispatcher.mode).to_string(),
            product_events_before: events_before,
            product_events_after: self.product_events_dispatched,
            selected_node_after: self.selected_node.clone(),
            revision_after: format!("r{}", self.session.project.revision.seq),
            png_sha256: None,
            error,
        })
    }
}

fn dispatch_play_key(session: &mut ForgeAppSession, key: &str) -> bool {
    let aliases: &[&str] = match key.to_ascii_lowercase().as_str() {
        "w" | "arrowup" => &["MoveUp", "Up", "w", "W"],
        "s" | "arrowdown" => &["MoveDown", "Down", "s", "S"],
        "a" | "arrowleft" => &["MoveLeft", "Left", "a", "A"],
        "d" | "arrowright" => &["MoveRight", "Right", "d", "D"],
        "space" | " " => &["Jump", "Action", "Space", "Interact"],
        _ => &[],
    };
    if dispatch_product_both(session, key) {
        return true;
    }
    for cand in aliases {
        if dispatch_product_both(session, cand) {
            return true;
        }
    }
    // Unbound keys, including Tab and Shift, must never run an unrelated handler.
    false
}

fn dispatch_product_both(session: &mut ForgeAppSession, evt: &str) -> bool {
    let ok = session.live.dispatch_event(evt, &[]).is_ok();
    if let Some(le) = session.live_edit.as_mut() {
        let _ = le.dispatch_live(evt, &[]);
    }
    ok
}

fn synthetic_char_key_events_studio(text: &str) -> Vec<Event> {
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

fn select_all_and_backspace_events_studio() -> Vec<Event> {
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

fn button_id_to_msg(id: &str) -> Option<StudioOverlayMsg> {
    match id {
        "toolkit-close" => return Some(StudioOverlayMsg::DismissToolkit),
        "inspector-close" => return Some(StudioOverlayMsg::ToggleInspector),
        "command-ai" | "toolkit-ai" => return Some(StudioOverlayMsg::ToggleAiBar),
        "toolkit-level" => return Some(StudioOverlayMsg::OpenGameplay3dStudio),
        "toolkit-animate" => return Some(StudioOverlayMsg::OpenAnimStudio),
        _ => {}
    }
    if let Some(idx) = id
        .strip_prefix("inspector-apply-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::ApplyInspectorField(idx));
    }
    if let Some(idx) = id
        .strip_prefix("slot-trigger-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::TriggerSlot(idx));
    }
    if let Some(idx) = id
        .strip_prefix("slot-recommend-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::UseSlotRecommendation(idx));
    }
    if let Some(idx) = id
        .strip_prefix("slot-defer-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::DeferSlot(idx));
    }
    if let Some(idx) = id
        .strip_prefix("slot-accept-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::AcceptSlotProposal(idx));
    }
    if let Some(idx) = id
        .strip_prefix("asset-play-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::AuditionAsset(idx));
    }
    if let Some(idx) = id
        .strip_prefix("asset-insert-3d-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::InsertGlbAsset(idx));
    }
    if let Some(idx) = id
        .strip_prefix("diag-item-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::JumpToDiagnostic(idx));
    }
    if let Some(idx) = id
        .strip_prefix("hierarchy-node-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::SelectHierarchyNode(idx));
    }
    if let Some(idx) = id
        .strip_prefix("memory-save-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::SaveMemoryEntry(idx));
    }
    if let Some(idx) = id
        .strip_prefix("memory-delete-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::DeleteMemoryEntry(idx));
    }
    if let Some(idx) = id
        .strip_prefix("workbench-file-")
        .and_then(|s| s.parse::<usize>().ok())
    {
        return Some(StudioOverlayMsg::SelectWorkbenchFile(idx));
    }
    match id {
        "workbench-toggle" => Some(StudioOverlayMsg::ToggleWorkbench),
        "workbench-tab-files" => Some(StudioOverlayMsg::SelectWorkbenchTab(WorkbenchTab::Files)),
        "workbench-tab-hierarchy" => Some(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Hierarchy,
        )),
        "workbench-tab-diagnostics" => Some(StudioOverlayMsg::SelectWorkbenchTab(
            WorkbenchTab::Diagnostics,
        )),
        "workbench-tab-assets" => Some(StudioOverlayMsg::SelectWorkbenchTab(WorkbenchTab::Assets)),
        "workbench-tab-memory" => Some(StudioOverlayMsg::SelectWorkbenchTab(WorkbenchTab::Memory)),
        "source-save-btn" => Some(StudioOverlayMsg::SourceEditorSave),
        "source-revert-btn" => Some(StudioOverlayMsg::SourceEditorRevert),
        "diag-ai-fix-btn" | "diag-ai-fix-files-btn" => Some(StudioOverlayMsg::AskAiFixDiagnostics),
        "memory-add-btn" => Some(StudioOverlayMsg::AddMemoryEntry),
        "asset-browse-btn" => Some(StudioOverlayMsg::BrowseAssetFile),
        "export-browse-btn" => Some(StudioOverlayMsg::BrowseExportDir),
        "ai-scope-single" => Some(StudioOverlayMsg::SetAiScopeTier(ScopeTier::SingleInstance)),
        "ai-scope-collection" => Some(StudioOverlayMsg::SetAiScopeTier(ScopeTier::Collection)),
        "ai-scope-rule" => Some(StudioOverlayMsg::SetAiScopeTier(ScopeTier::GeneratorRule)),
        "rename-preview-btn" => Some(StudioOverlayMsg::PreviewCrossFileRename),
        "rename-apply-btn" => Some(StudioOverlayMsg::ApplyCrossFileRename),
        "asset-kind-png" => Some(StudioOverlayMsg::AssetKindChanged(AssetKind::Png)),
        "asset-kind-mesh" => Some(StudioOverlayMsg::AssetKindChanged(AssetKind::MeshJson)),
        "asset-kind-glb" => Some(StudioOverlayMsg::AssetKindChanged(AssetKind::Glb)),
        "asset-kind-ogg" => Some(StudioOverlayMsg::AssetKindChanged(AssetKind::Ogg)),
        "asset-kind-wav" => Some(StudioOverlayMsg::AssetKindChanged(AssetKind::Wav)),
        "asset-import-btn" => Some(StudioOverlayMsg::ImportAsset),
        "asset-undo-btn" => Some(StudioOverlayMsg::UndoLastAsset),
        "mode-create" => Some(StudioOverlayMsg::SetMode(InteractionMode::Create)),
        "mode-edit" => Some(StudioOverlayMsg::SetMode(InteractionMode::Edit)),
        "mode-play" => Some(StudioOverlayMsg::SetMode(InteractionMode::Play)),
        "mode-pick" => Some(StudioOverlayMsg::SetMode(InteractionMode::Edit)),
        "action-undo" => Some(StudioOverlayMsg::Undo),
        "action-redo" => Some(StudioOverlayMsg::Redo),
        "accept-preview" => Some(StudioOverlayMsg::AcceptPreview),
        "ai-ask-btn" => Some(StudioOverlayMsg::AskAi),
        "ai-cancel-btn" => Some(StudioOverlayMsg::CancelAi),
        "ai-accept-btn" => Some(StudioOverlayMsg::AcceptAiProposal),
        "ai-reject-btn" => Some(StudioOverlayMsg::RejectAiProposal),
        "scope-confirm-btn" => Some(StudioOverlayMsg::ConfirmScope),
        "scope-fallback-single-btn" => Some(StudioOverlayMsg::FallbackSingleScope),
        "scope-cancel-btn" => Some(StudioOverlayMsg::CancelScope),
        "export-ac" => Some(StudioOverlayMsg::ExportAc),
        "export-a2r" => Some(StudioOverlayMsg::ExportA2r),
        "export-bundle-toggle" => Some(StudioOverlayMsg::ToggleExportModal),
        "export-cancel-btn" => Some(StudioOverlayMsg::CancelExport),
        "export-open-dir-btn" => Some(StudioOverlayMsg::OpenExportDir),
        "export-close-btn" => Some(StudioOverlayMsg::CloseExportModal),
        "export-backend-ac" => Some(StudioOverlayMsg::ExportBackendSelected(OutputBackend::Ac)),
        "export-backend-a2r" => Some(StudioOverlayMsg::ExportBackendSelected(OutputBackend::A2r)),
        "export-build-btn" => Some(StudioOverlayMsg::BuildExportBundle),
        "confirm-reset" => Some(StudioOverlayMsg::ConfirmReset),
        "cancel-reset" => Some(StudioOverlayMsg::CancelReset),
        "return-home" => Some(StudioOverlayMsg::ReturnHome),
        "studio-theme-family" => Some(StudioOverlayMsg::CycleThemeFamily),
        "studio-theme-mode" => Some(StudioOverlayMsg::ToggleThemeMode),
        "studio-studios-toggle" => Some(StudioOverlayMsg::ToggleStudiosMenu),
        "studios-menu-close" => Some(StudioOverlayMsg::CloseStudiosMenu),
        "open-tileset-studio" => Some(StudioOverlayMsg::OpenTileSetStudio),
        "tileset-close-btn" => Some(StudioOverlayMsg::CloseTileSetStudio),
        "tileset-size-16" => Some(StudioOverlayMsg::SetTileGridSize(16)),
        "tileset-size-32" => Some(StudioOverlayMsg::SetTileGridSize(32)),
        "tileset-size-64" => Some(StudioOverlayMsg::SetTileGridSize(64)),
        "tileset-mode-cardinal4" => {
            Some(StudioOverlayMsg::SetAutoTileMode(AutoTileMode::Cardinal4))
        }
        "tileset-mode-blob47" => Some(StudioOverlayMsg::SetAutoTileMode(AutoTileMode::Blob47)),
        "tileset-physics-floating" => {
            Some(StudioOverlayMsg::SetMotionMode2d(MotionMode2d::Floating))
        }
        "tileset-physics-grounded" => {
            Some(StudioOverlayMsg::SetMotionMode2d(MotionMode2d::Grounded))
        }
        "tileset-tile-1" => Some(StudioOverlayMsg::SelectTileId(1)),
        "tileset-tile-2" => Some(StudioOverlayMsg::SelectTileId(2)),
        "tileset-tile-3" => Some(StudioOverlayMsg::SelectTileId(3)),
        "tileset-tile-4" => Some(StudioOverlayMsg::SelectTileId(4)),
        "tileset-toggle-solid" => Some(StudioOverlayMsg::ToggleSelectedTileSolid),
        "tileset-save-btn" => Some(StudioOverlayMsg::SaveTileSet),
        "toggle-tilemap-paint" => Some(StudioOverlayMsg::ToggleTileMapPaint),
        "tilemap-paint-close" => Some(StudioOverlayMsg::CloseTileMapPaint),
        "tilemap-tool-brush" => Some(StudioOverlayMsg::SetTileTool(TileTool::Brush)),
        "tilemap-tool-autotile" => Some(StudioOverlayMsg::SetTileTool(TileTool::AutoTile)),
        "tilemap-tool-erase" => Some(StudioOverlayMsg::SetTileTool(TileTool::Erase)),
        "tilemap-tool-eyedrop" => Some(StudioOverlayMsg::SetTileTool(TileTool::Eyedrop)),
        "tilemap-terrain-ground" => Some(StudioOverlayMsg::SelectTileTerrain(1)),
        "tilemap-terrain-wall" => Some(StudioOverlayMsg::SelectTileTerrain(2)),
        "tilemap-undo-btn" => Some(StudioOverlayMsg::TileMapUndo),
        "tilemap-redo-btn" => Some(StudioOverlayMsg::TileMapRedo),
        "tilemap-save-btn" => Some(StudioOverlayMsg::SaveTileMap),
        "open-anim-studio" => Some(StudioOverlayMsg::OpenAnimStudio),
        "anim-close-btn" => Some(StudioOverlayMsg::CloseAnimStudio),
        "anim-play-toggle" => Some(StudioOverlayMsg::AnimTogglePlay),
        "anim-prev-frame" => Some(StudioOverlayMsg::AnimPrevFrame),
        "anim-next-frame" => Some(StudioOverlayMsg::AnimNextFrame),
        "anim-onion-toggle" => Some(StudioOverlayMsg::AnimToggleOnion),
        "anim-speed-05" => Some(StudioOverlayMsg::AnimSetSpeed(0.5)),
        "anim-speed-10" => Some(StudioOverlayMsg::AnimSetSpeed(1.0)),
        "anim-speed-20" => Some(StudioOverlayMsg::AnimSetSpeed(2.0)),
        "anim-slice-4x2" => Some(StudioOverlayMsg::AnimSetSliceGrid(4, 2)),
        "anim-slice-6x1" => Some(StudioOverlayMsg::AnimSetSliceGrid(6, 1)),
        "anim-clip-0" => Some(StudioOverlayMsg::AnimSelectClip(0)),
        "anim-clip-1" => Some(StudioOverlayMsg::AnimSelectClip(1)),
        "anim-clip-2" => Some(StudioOverlayMsg::AnimSelectClip(2)),
        "anim-clip-3" => Some(StudioOverlayMsg::AnimSelectClip(3)),
        "anim-frames-4" => Some(StudioOverlayMsg::AnimSetAiFrames(4)),
        "anim-frames-6" => Some(StudioOverlayMsg::AnimSetAiFrames(6)),
        "anim-frames-8" => Some(StudioOverlayMsg::AnimSetAiFrames(8)),
        "anim-ai-generate" => Some(StudioOverlayMsg::AnimGenerateAiKeyframes),
        "anim-save-btn" => Some(StudioOverlayMsg::SaveAnimDoc),
        "open-char-foundry" | "wardrobe-to-foundry" => Some(StudioOverlayMsg::OpenCharFoundry),
        "close-char-foundry" => Some(StudioOverlayMsg::CloseCharFoundry),
        "open-wardrobe-studio" | "char-to-wardrobe" => Some(StudioOverlayMsg::OpenWardrobeStudio),
        "close-wardrobe-studio" => Some(StudioOverlayMsg::CloseWardrobeStudio),
        "char-turn" => Some(StudioOverlayMsg::CharCycleFacing),
        "char-step-frame" => Some(StudioOverlayMsg::CharStepFrame),
        "char-randomize" => Some(StudioOverlayMsg::CharRandomize),
        "char-seed-prev" => Some(StudioOverlayMsg::CharStepSeed(-1)),
        "char-seed-next" => Some(StudioOverlayMsg::CharStepSeed(1)),
        "char-face-next" => Some(StudioOverlayMsg::CharCycleFace),
        "char-hair-next" => Some(StudioOverlayMsg::CharCycleHair),
        "char-height-dec" => Some(StudioOverlayMsg::CharAdjustHeight(-0.05)),
        "char-height-inc" => Some(StudioOverlayMsg::CharAdjustHeight(0.05)),
        "char-batch-npcs" => Some(StudioOverlayMsg::CharBatchNpcs),
        "char-select-hero" => Some(StudioOverlayMsg::CharSelectChar("hero".into())),
        "char-save" => Some(StudioOverlayMsg::SaveCharStudio),
        "gear-slot-head" => Some(StudioOverlayMsg::GearSelectSlot(GearSlot::Head)),
        "gear-slot-armor" => Some(StudioOverlayMsg::GearSelectSlot(GearSlot::Armor)),
        "gear-slot-cape" => Some(StudioOverlayMsg::GearSelectSlot(GearSlot::Cape)),
        "gear-slot-mainhand" => Some(StudioOverlayMsg::GearSelectSlot(GearSlot::MainHand)),
        "gear-slot-offhand" => Some(StudioOverlayMsg::GearSelectSlot(GearSlot::OffHand)),
        "gear-unequip-slot" => Some(StudioOverlayMsg::GearUnequipSlot),
        "gear-generate" => Some(StudioOverlayMsg::GearGenerate),
        "gear-save" => Some(StudioOverlayMsg::SaveWardrobeStudio),
        "gear-atk-dec" => Some(StudioOverlayMsg::GearAdjustStat("atk", -2)),
        "gear-atk-inc" => Some(StudioOverlayMsg::GearAdjustStat("atk", 2)),
        "gear-def-dec" => Some(StudioOverlayMsg::GearAdjustStat("def", -2)),
        "gear-def-inc" => Some(StudioOverlayMsg::GearAdjustStat("def", 2)),
        "gear-spd-dec" => Some(StudioOverlayMsg::GearAdjustStat("spd", -1)),
        "gear-spd-inc" => Some(StudioOverlayMsg::GearAdjustStat("spd", 1)),
        "gear-hp-dec" => Some(StudioOverlayMsg::GearAdjustStat("hp", -10)),
        "gear-hp-inc" => Some(StudioOverlayMsg::GearAdjustStat("hp", 10)),
        "gear-quality-next" => Some(StudioOverlayMsg::GearCycleQuality),
        "open-rig-studio" => Some(StudioOverlayMsg::OpenRigStudio),
        "close-rig-studio" => Some(StudioOverlayMsg::CloseRigStudio),
        "rig-save" => Some(StudioOverlayMsg::SaveRigStudio),
        "rig-tool-pose" => Some(StudioOverlayMsg::RigSetTool(RigTool::Pose)),
        "rig-tool-weight" => Some(StudioOverlayMsg::RigSetTool(RigTool::WeightPaint)),
        "rig-tool-ik" => Some(StudioOverlayMsg::RigSetTool(RigTool::IkTarget)),
        "rig-toggle-weights" => Some(StudioOverlayMsg::RigToggleWeights),
        "rig-rot-dec" => Some(StudioOverlayMsg::RigRotateBone(-0.22)),
        "rig-rot-inc" => Some(StudioOverlayMsg::RigRotateBone(0.22)),
        "rig-len-dec" => Some(StudioOverlayMsg::RigResizeBone(-1.5)),
        "rig-len-inc" => Some(StudioOverlayMsg::RigResizeBone(1.5)),
        "rig-paint-weight" => Some(StudioOverlayMsg::RigPaintWeightCenter),
        "rig-reset-pose" => Some(StudioOverlayMsg::RigResetPose),
        "rig-ik-twobone" => Some(StudioOverlayMsg::RigSetSolver(RigIkSolver::TwoBone)),
        "rig-ik-fabrik" => Some(StudioOverlayMsg::RigSetSolver(RigIkSolver::Fabrik)),
        "rig-ik-ccd" => Some(StudioOverlayMsg::RigSetSolver(RigIkSolver::Ccd)),
        "rig-chain-arm-r" => Some(StudioOverlayMsg::RigSetChain("arm_r")),
        "rig-chain-arm-l" => Some(StudioOverlayMsg::RigSetChain("arm_l")),
        "rig-chain-spine-arm" => Some(StudioOverlayMsg::RigSetChain("spine_arm")),
        "rig-chain-leg-r" => Some(StudioOverlayMsg::RigSetChain("leg_r")),
        "rig-ik-left" => Some(StudioOverlayMsg::RigNudgeIk(-3.0, 0.0)),
        "rig-ik-right" => Some(StudioOverlayMsg::RigNudgeIk(3.0, 0.0)),
        "rig-ik-up" => Some(StudioOverlayMsg::RigNudgeIk(0.0, 3.0)),
        "rig-ik-down" => Some(StudioOverlayMsg::RigNudgeIk(0.0, -3.0)),
        "rig-solve-ik" => Some(StudioOverlayMsg::RigSolveIk),
        "rig-record-key" => Some(StudioOverlayMsg::RigRecordKeyframe),
        "rig-play-toggle" => Some(StudioOverlayMsg::RigTogglePlay),
        "rig-step-clip" => Some(StudioOverlayMsg::RigStepClip),
        "rig-bake-anim" => Some(StudioOverlayMsg::RigBakeToAnim),
        "open-fx-studio" => Some(StudioOverlayMsg::OpenFxStudio),
        "close-fx-studio" => Some(StudioOverlayMsg::CloseFxStudio),
        "fx-save" => Some(StudioOverlayMsg::SaveFxStudio),
        "fx-preset-fireflies" => Some(StudioOverlayMsg::FxSetPreset(Fx2dPresetKind::Fireflies)),
        "fx-preset-rain" => Some(StudioOverlayMsg::FxSetPreset(Fx2dPresetKind::Rain)),
        "fx-preset-snow" => Some(StudioOverlayMsg::FxSetPreset(Fx2dPresetKind::Snow)),
        "fx-preset-petals" => Some(StudioOverlayMsg::FxSetPreset(Fx2dPresetKind::Petals)),
        "fx-preset-soil" => Some(StudioOverlayMsg::FxSetPreset(Fx2dPresetKind::SoilBurst)),
        "fx-preset-water" => Some(StudioOverlayMsg::FxSetPreset(Fx2dPresetKind::WaterSplash)),
        "fx-preset-none" => Some(StudioOverlayMsg::FxSetPreset(Fx2dPresetKind::None)),
        "fx-tod-midnight" => Some(StudioOverlayMsg::FxSetTimeOfDay(0.0)),
        "fx-tod-dawn" => Some(StudioOverlayMsg::FxSetTimeOfDay(0.25)),
        "fx-tod-noon" => Some(StudioOverlayMsg::FxSetTimeOfDay(0.50)),
        "fx-tod-dusk" => Some(StudioOverlayMsg::FxSetTimeOfDay(0.78)),
        "fx-toggle-ambient" => Some(StudioOverlayMsg::FxToggleAmbient),
        "fx-toggle-auto" => Some(StudioOverlayMsg::FxToggleDayNightAuto),
        "fx-add-light" => Some(StudioOverlayMsg::FxAddTorch),
        "fx-clear-lights" => Some(StudioOverlayMsg::FxClearExtraLights),
        "fx-step-preview" => Some(StudioOverlayMsg::FxStepPreview),
        "open-gameplay3d-studio" => Some(StudioOverlayMsg::OpenGameplay3dStudio),
        "close-gameplay3d-studio" => Some(StudioOverlayMsg::CloseGameplay3dStudio),
        "gp3d-add-crystal" => Some(StudioOverlayMsg::Gameplay3dAddCrystal),
        "gp3d-remove-crystal" => Some(StudioOverlayMsg::Gameplay3dRemoveCrystal),
        "gp3d-atmo-day" => Some(StudioOverlayMsg::Gameplay3dSetAtmosphere(
            Atmosphere3dPreset::Day,
        )),
        "gp3d-atmo-dusk" => Some(StudioOverlayMsg::Gameplay3dSetAtmosphere(
            Atmosphere3dPreset::Dusk,
        )),
        "gp3d-atmo-night" => Some(StudioOverlayMsg::Gameplay3dSetAtmosphere(
            Atmosphere3dPreset::Night,
        )),
        "gp3d-cycle-hp" => Some(StudioOverlayMsg::Gameplay3dCycleMaxHp),
        "gp3d-hazard-faster" => Some(StudioOverlayMsg::Gameplay3dAdjustHazardSpeed(0.6)),
        "gp3d-save" => Some(StudioOverlayMsg::SaveGameplay3dStudio),
        "open-input-studio" => Some(StudioOverlayMsg::OpenInputMapStudio),
        "close-input-studio" => Some(StudioOverlayMsg::CloseInputMapStudio),
        "input-save" => Some(StudioOverlayMsg::SaveInputAudioStudio),
        "input-apply-rebind" => Some(StudioOverlayMsg::InputApplyRebind),
        "audio-toggle-mute" => Some(StudioOverlayMsg::AudioToggleMute),
        "audio-test-jump" => Some(StudioOverlayMsg::AudioTestEvent("jump".to_string())),
        "audio-test-interact" => Some(StudioOverlayMsg::AudioTestEvent("interact".to_string())),
        "audio-test-hit" => Some(StudioOverlayMsg::AudioTestEvent("hit".to_string())),
        other if other.starts_with("input-action-") => Some(StudioOverlayMsg::InputSelectAction(
            other.trim_start_matches("input-action-").to_string(),
        )),
        other if other.starts_with("rig-bone-") => other
            .trim_start_matches("rig-bone-")
            .parse::<usize>()
            .ok()
            .map(StudioOverlayMsg::RigSelectBone),
        other if other.starts_with("char-skin-") => other
            .trim_start_matches("char-skin-")
            .parse::<u8>()
            .ok()
            .map(StudioOverlayMsg::CharSetSkin),
        other if other.starts_with("char-hair-color-") => other
            .trim_start_matches("char-hair-color-")
            .parse::<u8>()
            .ok()
            .map(StudioOverlayMsg::CharSetHairColor),
        other if other.starts_with("char-eye-") => other
            .trim_start_matches("char-eye-")
            .parse::<u8>()
            .ok()
            .map(StudioOverlayMsg::CharSetEyeColor),
        other if other.starts_with("char-build-") => other
            .trim_start_matches("char-build-")
            .parse::<u8>()
            .ok()
            .map(StudioOverlayMsg::CharSetBodyBuild),
        other if other.starts_with("char-select-npc-") => other
            .trim_start_matches("char-select-npc-")
            .parse::<usize>()
            .ok()
            .map(|i| StudioOverlayMsg::CharSelectChar(format!("npc_{:02}", i + 1))),
        other if other.starts_with("gear-item-") => other
            .trim_start_matches("gear-item-")
            .parse::<usize>()
            .ok()
            .map(StudioOverlayMsg::GearEquipIndex),
        other if other.starts_with("gear-tint-") => other
            .trim_start_matches("gear-tint-")
            .parse::<usize>()
            .ok()
            .map(StudioOverlayMsg::GearSetTint),
        "inspector-toggle" => Some(StudioOverlayMsg::ToggleInspector),
        "studio-settings-toggle" => Some(StudioOverlayMsg::ToggleSettingsModal),
        "studio-settings-close" => Some(StudioOverlayMsg::CloseSettingsModal),
        other if other.starts_with("studio-theme-family-") => {
            Some(StudioOverlayMsg::SelectThemeFamily(
                other.trim_start_matches("studio-theme-family-").to_string(),
            ))
        }
        other if other.starts_with("studio-theme-mode-") => {
            Some(StudioOverlayMsg::SelectThemeMode(
                other.trim_start_matches("studio-theme-mode-").to_string(),
            ))
        }
        _ => None,
    }
}
