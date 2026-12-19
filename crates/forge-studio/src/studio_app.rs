//! Studio runtime state, Iced SurfaceUIs, and single-receiver interaction routing.

use crate::anim_studio::{sampled_frame_handle, AnimPreviewCanvas, SpriteAnimStudioState};
use crate::authoring::{
    build_proposal_diffs, AuthoringUiState, PendingAiProposal, PendingScopeModal,
};
use crate::canvas2d::{
    decode_png_sprites, fit_2d_viewport, hit_test_gizmo_2d, pick_shape_at_logical,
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
    button, canvas, checkbox, column, container, image as iced_image, progress_bar, row,
    scrollable, slider, text, text_editor, text_input, themer, toggler, Space,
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

/// Messages produced by interacting inside the created product surface.
#[derive(Clone, Debug)]
pub enum ProductMsg {
    Interact(String),
    InputChanged(String, String),
    AppAction(String),
    ToggleBool(String, bool),
    SliderChanged(String, f32),
    SelectChanged(String, String),
}

/// Iced `SurfaceUi` rendering the live product view derived from `ForgeAppSession`.
#[derive(Clone, Debug)]
pub struct ProductSurfaceUi {
    pub profile: ProjectProfileKind,
    pub project_title: String,
    pub revision_label: String,
    pub theme_family: String,
    pub theme_mode: String,
    pub hud_visible: bool,
    pub workbench_open: bool,
    pub inspector_visible: bool,
    pub accent_name: String,
    pub accent_rgb: [f32; 3],
    pub texts: Vec<String>,
    pub states: BTreeMap<String, String>,
    pub view_tree: Vec<VerifiedWidgetElement>,
    pub input_drafts: BTreeMap<String, String>,
    pub sprite_handles: BTreeMap<String, ImageHandle>,
    pub sprite_cache_rev: u64,
    pub tilemap: Option<ForgeTileMapDoc>,
    pub tileset: Option<TileSetV2>,
    pub tilemap_paint_active: bool,
    pub actor_sprite_override: Option<ImageHandle>,
    pub play_hud_line: Option<String>,
    pub play_3d_banner: Option<(String, bool)>,
    pub fx_lighting: Option<ForgeFxLightingDoc>,
    pub fx_particles: Vec<CanvasParticleDot>,
    pub gameplay_draw: Option<Gameplay2dDrawState>,
    pub play_debug: Option<PlayDebugSnapshot>,
    pub scene_shapes: Vec<VerifiedSceneShape>,
    pub viewport: ViewportTransform,
    pub selected_node: Option<String>,
    pub selected_instance: Option<String>,
    pub show_gizmo: bool,
    pub gizmo_preview_pos: Option<(String, [f32; 2])>,
    pub interaction_count: usize,
    pub primary_event: Option<String>,
    pub app_data: AppDataStore,
    pub pending_clicked: Option<String>,
    pub pending_input: Option<(String, String)>,
    pub pending_app_action: Option<String>,
    pub pending_bool: Option<(String, bool)>,
    pub pending_slider: Option<(String, f32)>,
    pub pending_select: Option<(String, String)>,
}

impl Default for ProductSurfaceUi {
    fn default() -> Self {
        Self {
            profile: ProjectProfileKind::UiWidget,
            project_title: String::new(),
            revision_label: String::new(),
            theme_family: "scaffold".to_string(),
            theme_mode: "light".to_string(),
            hud_visible: true,
            workbench_open: false,
            inspector_visible: false,
            accent_name: String::new(),
            accent_rgb: [0.16, 0.38, 0.78],
            texts: Vec::new(),
            states: BTreeMap::new(),
            view_tree: Vec::new(),
            input_drafts: BTreeMap::new(),
            sprite_handles: BTreeMap::new(),
            sprite_cache_rev: 0,
            tilemap: None,
            tileset: None,
            tilemap_paint_active: false,
            actor_sprite_override: None,
            play_hud_line: None,
            play_3d_banner: None,
            fx_lighting: None,
            fx_particles: Vec::new(),
            gameplay_draw: None,
            play_debug: None,
            scene_shapes: Vec::new(),
            viewport: ViewportTransform::default(),
            selected_node: None,
            selected_instance: None,
            show_gizmo: false,
            gizmo_preview_pos: None,
            interaction_count: 0,
            primary_event: None,
            app_data: AppDataStore::default(),
            pending_clicked: None,
            pending_input: None,
            pending_app_action: None,
            pending_bool: None,
            pending_slider: None,
            pending_select: None,
        }
    }
}

impl ProductSurfaceUi {
    pub fn sync_from_session(&mut self, session: &mut ForgeAppSession) {
        self.profile = session.live.profile;
        self.viewport = session.viewport;
        self.project_title = session.project.revision.project_id.clone();
        self.revision_label = format!("r{}", session.project.revision.seq);
        self.view_tree = session.live.view_tree().to_vec();
        if self.sprite_cache_rev != session.project.revision.seq {
            self.sprite_handles = decode_png_sprites(&session.project.asset_files);
            self.sprite_cache_rev = session.project.revision.seq;
        }
        if let Some(obs) = session.live_edit.as_mut().and_then(|le| le.observe().ok()) {
            self.texts = obs.texts;
            self.states = obs
                .states
                .into_iter()
                .map(|(k, v)| (k, format_component_field_value(&v)))
                .collect();
            self.scene_shapes.clear();
        } else if let Ok(obs) = session.live.observe() {
            self.texts = obs.texts;
            self.states = obs.states;
            self.scene_shapes = obs.scene_shapes;
        }
        for (k, v) in &self.input_drafts {
            self.states.entry(k.clone()).or_insert_with(|| v.clone());
        }
        self.selected_node = session
            .selection
            .as_ref()
            .and_then(|sel| sel.source_key.as_ref().map(SourceKey::canonical));
        self.show_gizmo = session.dispatcher.mode == InteractionMode::Edit;
        self.selected_instance = session.selection.as_ref().and_then(|sel| {
            sel.instance_path.last().cloned().or_else(|| {
                sel.source_key
                    .as_ref()
                    .and_then(|k| k.instance_path.last().cloned())
            })
        });
        let (fam_opt, mode_opt) = extract_project_theme_directive(&session.project.source_files);
        self.theme_family = fam_opt.unwrap_or_else(|| "scaffold".to_string());
        self.theme_mode = mode_opt.unwrap_or_else(|| "light".to_string());
        let (accent_name, accent_rgb) = infer_accent_color(&session.project, &self.states);
        self.accent_name = accent_name;
        self.accent_rgb = accent_rgb;
        self.primary_event =
            session
                .project
                .source_index
                .entries
                .iter()
                .find_map(|e| match &e.kind {
                    SourceEntryKind::Handler { msg } => Some(msg.clone()),
                    _ => None,
                });
    }
}

fn format_component_field_value(val: &ComponentFieldValue) -> String {
    match val {
        ComponentFieldValue::Int(i) => i.to_string(),
        ComponentFieldValue::Bool(b) => b.to_string(),
        ComponentFieldValue::Str(s) => s.clone(),
        ComponentFieldValue::F32(f) => f.to_string(),
        ComponentFieldValue::F64(f) => f.to_string(),
    }
}

fn tree_has_buttons(nodes: &[VerifiedWidgetElement]) -> bool {
    nodes
        .iter()
        .any(|n| (n.tag == "button" && n.onclick_msg.is_some()) || tree_has_buttons(&n.children))
}

fn wrap_autoui_box<'a, M: 'a>(
    inner: Element<'a, M, iced::Theme, iced_wgpu::Renderer>,
    box_style: &AutoUiBoxStyle,
) -> Element<'a, M, iced::Theme, iced_wgpu::Renderer> {
    if !box_style.has_box_chrome() && !box_style.fill_width && !box_style.fill_height {
        return inner;
    }
    let mut c = container(inner);
    if let Some(pad) = box_style.padding {
        c = c.padding(pad);
    }
    if box_style.fill_width {
        c = c.width(Length::Fill);
    }
    if box_style.fill_height {
        c = c.height(Length::Fill);
    }
    if box_style.align_center {
        c = c.align_x(Alignment::Center);
    }
    if box_style.has_box_chrome() {
        let st = box_style.clone();
        c = c.style(move |_| st.to_container_style());
    }
    c.into()
}

fn resolve_product_sprite<'a>(
    src: Option<&str>,
    sprites: &'a BTreeMap<String, ImageHandle>,
) -> Option<&'a ImageHandle> {
    let raw = src?.trim();
    if let Some(h) = sprites.get(raw) {
        return Some(h);
    }
    let norm = raw.trim_start_matches("./").replace('\\', "/");
    if let Some(h) = sprites.get(&norm) {
        return Some(h);
    }
    sprites
        .iter()
        .find(|(k, _)| k.ends_with(&norm) || norm.ends_with(k.as_str()))
        .map(|(_, h)| h)
}

fn render_product_node<'a>(
    node: &'a VerifiedWidgetElement,
    texts: &'a [String],
    states: &'a BTreeMap<String, String>,
    drafts: &'a BTreeMap<String, String>,
    app_data: &'a AppDataStore,
    sprites: &'a BTreeMap<String, ImageHandle>,
    tokens: &ResolvedThemeTokens,
) -> Element<'a, ProductMsg, iced::Theme, iced_wgpu::Renderer> {
    if let Some(cond) = node.cond.as_deref() {
        if !app_data.eval_condition(cond, states) {
            return Space::new().height(0).into();
        }
    }
    let box_style = AutoUiBoxStyle::from_class_str(node.style.as_deref(), tokens);
    match node.tag.as_str() {
        "if" => {
            let branch = if node
                .cond
                .as_deref()
                .map(|c| app_data.eval_condition(c, states))
                .unwrap_or(true)
            {
                &node.children
            } else {
                &node.else_children
            };
            let mut c = column![].spacing(box_style.gap.unwrap_or(6.0));
            for child in branch {
                c = c.push(render_product_node(
                    child, texts, states, drafts, app_data, sprites, tokens,
                ));
            }
            wrap_autoui_box(c.into(), &box_style)
        }
        "col" => {
            let mut c = column![].spacing(box_style.gap.unwrap_or(8.0));
            if let Some(align) = box_style.align_opt() {
                c = c.align_x(align);
            }
            for child in &node.children {
                c = c.push(render_product_node(
                    child, texts, states, drafts, app_data, sprites, tokens,
                ));
            }
            wrap_autoui_box(c.into(), &box_style)
        }
        "row" => {
            let mut r = row![]
                .spacing(box_style.gap.unwrap_or(8.0))
                .align_y(Alignment::Center);
            for child in &node.children {
                r = r.push(render_product_node(
                    child, texts, states, drafts, app_data, sprites, tokens,
                ));
            }
            wrap_autoui_box(r.into(), &box_style)
        }
        "card" => {
            let mut c = column![].spacing(box_style.gap.unwrap_or(8.0));
            for child in &node.children {
                c = c.push(render_product_node(
                    child, texts, states, drafts, app_data, sprites, tokens,
                ));
            }
            let tc = tokens.clone();
            container(c)
                .padding(box_style.padding.unwrap_or(12.0.into()))
                .width(Length::Fill)
                .style(move |_| tc.surface_card())
                .into()
        }
        "scrollable" | "scroll" => {
            let mut c = column![].spacing(box_style.gap.unwrap_or(6.0));
            for child in &node.children {
                c = c.push(render_product_node(
                    child, texts, states, drafts, app_data, sprites, tokens,
                ));
            }
            let sc = scrollable(c)
                .height(Length::Fixed(210.0))
                .width(Length::Fill);
            wrap_autoui_box(sc.into(), &box_style)
        }
        "tabs" => {
            let pages: Vec<&VerifiedWidgetElement> =
                node.children.iter().filter(|ch| ch.tag == "page").collect();
            let first_id = pages
                .first()
                .and_then(|p| p.page_id.as_deref().or(p.label.as_deref()))
                .unwrap_or("tasks");
            let active_page = app_data.get_str("active_page").unwrap_or(first_id);
            let mut tab_bar = row![].spacing(6).align_y(Alignment::Center);
            if !pages.is_empty() {
                for pg in &pages {
                    let pid = pg
                        .page_id
                        .as_deref()
                        .or(pg.label.as_deref())
                        .unwrap_or("page");
                    let title = pg.label.as_deref().unwrap_or(pid);
                    let active = pid.eq_ignore_ascii_case(active_page);
                    let tb = tokens.clone();
                    let action = format!("@page:{pid}");
                    tab_bar = tab_bar.push(
                        container(
                            button(text(title).size(12))
                                .padding([5, 12])
                                .on_press(ProductMsg::AppAction(action))
                                .style(move |_, status| tb.button_tab_style(active, status)),
                        )
                        .id(Id::from(format!("product-tab-{pid}"))),
                    );
                }
            } else {
                for opt in &node.options {
                    let active = opt.eq_ignore_ascii_case(active_page);
                    let tb = tokens.clone();
                    let action = format!("@page:{opt}");
                    tab_bar = tab_bar.push(
                        container(
                            button(text(opt.clone()).size(12))
                                .padding([5, 12])
                                .on_press(ProductMsg::AppAction(action))
                                .style(move |_, status| tb.button_tab_style(active, status)),
                        )
                        .id(Id::from(format!("product-tab-{opt}"))),
                    );
                }
            }
            let mut out = column![tab_bar].spacing(10);
            for child in &node.children {
                if child.tag == "page" {
                    let pid = child
                        .page_id
                        .as_deref()
                        .or(child.label.as_deref())
                        .unwrap_or("page");
                    if pid.eq_ignore_ascii_case(active_page) {
                        out = out.push(render_product_node(
                            child, texts, states, drafts, app_data, sprites, tokens,
                        ));
                    }
                } else {
                    out = out.push(render_product_node(
                        child, texts, states, drafts, app_data, sprites, tokens,
                    ));
                }
            }
            wrap_autoui_box(out.into(), &box_style)
        }
        "page" => {
            let mut c = column![].spacing(box_style.gap.unwrap_or(8.0));
            for child in &node.children {
                c = c.push(render_product_node(
                    child, texts, states, drafts, app_data, sprites, tokens,
                ));
            }
            wrap_autoui_box(c.into(), &box_style)
        }
        "list" | "for" | "for_each" => {
            let list_name = node
                .for_source
                .as_deref()
                .or(node.bind_field.as_deref())
                .unwrap_or("todos")
                .trim_start_matches('.')
                .to_string();
            let items = app_data.filtered_list_items(&list_name);
            let mut c = column![].spacing(6);
            if items.is_empty() {
                c = c.push(
                    text("No items yet.")
                        .size(13)
                        .color(tokens.muted_foreground),
                );
            } else {
                for item in items {
                    let item_id = item.id.clone();
                    let list_toggle = list_name.clone();
                    let list_tag = list_name.clone();
                    let list_del = list_name.clone();
                    let toggle_act = format!("@list:toggle:{list_toggle}:{item_id}");
                    let tag_act = format!("@list:cycle_tag:{list_tag}:{item_id}");
                    let del_act = format!("@list:delete:{list_del}:{item_id}");
                    let tb_row = tokens.clone();
                    let tb_tag = tokens.clone();
                    let tb_del = tokens.clone();
                    let tag_lbl = item.tag.clone();
                    let title_col = if item.done {
                        tokens.muted_foreground
                    } else {
                        tokens.foreground
                    };
                    let item_row = container(
                        row![
                            checkbox(item.done)
                                .label(item.title.clone())
                                .size(16)
                                .text_size(13)
                                .on_toggle(move |_| ProductMsg::AppAction(toggle_act.clone())),
                            Space::new().width(Length::Fill),
                            container(
                                button(text(format!("[{tag_lbl}]")).size(11).color(title_col))
                                    .padding([2, 6])
                                    .on_press(ProductMsg::AppAction(tag_act))
                                    .style(move |_, status| tb_tag.button_secondary_style(status)),
                            )
                            .id(Id::from(format!("product-list-tag-{item_id}"))),
                            container(
                                button(text("Del").size(11))
                                    .padding([2, 8])
                                    .on_press(ProductMsg::AppAction(del_act))
                                    .style(move |_, status| tb_del.button_secondary_style(status)),
                            )
                            .id(Id::from(format!("product-list-del-{item_id}"))),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([6, 10])
                    .width(Length::Fill)
                    .style(move |_| tb_row.surface_card());
                    c = c.push(item_row);
                }
            }
            wrap_autoui_box(c.into(), &box_style)
        }
        "checkbox" => {
            let field = node
                .bind_field
                .clone()
                .or_else(|| node.label.clone())
                .unwrap_or_else(|| "checked".to_string());
            let checked = app_data.get_bool(&field, false);
            let label = node.label.clone().unwrap_or_else(|| field.clone());
            container(
                checkbox(checked)
                    .label(label)
                    .size(16)
                    .text_size(13)
                    .on_toggle(move |v| ProductMsg::ToggleBool(field.clone(), v)),
            )
            .id(Id::from(format!(
                "product-checkbox-{}",
                node.bind_field.as_deref().unwrap_or("check")
            )))
            .into()
        }
        "switch" | "toggle" => {
            let field = node
                .bind_field
                .clone()
                .or_else(|| node.label.clone())
                .unwrap_or_else(|| "enabled".to_string());
            let checked = app_data.get_bool(&field, false);
            let label = node.label.clone().unwrap_or_else(|| field.clone());
            container(
                toggler(checked)
                    .label(label)
                    .size(18)
                    .text_size(13)
                    .on_toggle(move |v| ProductMsg::ToggleBool(field.clone(), v)),
            )
            .id(Id::from(format!(
                "product-switch-{}",
                node.bind_field.as_deref().unwrap_or("switch")
            )))
            .into()
        }
        "select" | "picker" => {
            let field = node
                .bind_field
                .clone()
                .or_else(|| node.label.clone())
                .unwrap_or_else(|| "filter".to_string());
            let current = app_data
                .get_str(&field)
                .map(str::to_string)
                .unwrap_or_else(|| node.options.first().cloned().unwrap_or_default());
            let mut r = row![].spacing(6).align_y(Alignment::Center);
            if let Some(lbl) = &node.label {
                r = r.push(
                    text(format!("{lbl}:"))
                        .size(12)
                        .color(tokens.muted_foreground),
                );
            }
            for opt in &node.options {
                let active = current.eq_ignore_ascii_case(opt);
                let tb = tokens.clone();
                let fk = field.clone();
                let ov = opt.clone();
                r = r.push(
                    container(
                        button(text(opt.clone()).size(11))
                            .padding([4, 10])
                            .on_press(ProductMsg::SelectChanged(fk, ov))
                            .style(move |_, status| tb.button_tab_style(active, status)),
                    )
                    .id(Id::from(format!("product-select-{field}-{opt}"))),
                );
            }
            wrap_autoui_box(r.into(), &box_style)
        }
        "slider" => {
            let field = node
                .bind_field
                .clone()
                .or_else(|| node.label.clone())
                .unwrap_or_else(|| "slider".to_string());
            let min_v = node.min_val.unwrap_or(0.0);
            let max_v = node.max_val.unwrap_or(100.0).max(min_v + 0.1);
            let val = app_data
                .get_f32(&field, (min_v + max_v) * 0.5)
                .clamp(min_v, max_v);
            let label = node.label.clone().unwrap_or_else(|| field.clone());
            let fk = field.clone();
            let r = row![
                text(format!("{label}: {val:.0}"))
                    .size(13)
                    .width(Length::Fixed(130.0)),
                container(slider(min_v..=max_v, val, move |v| {
                    ProductMsg::SliderChanged(fk.clone(), v)
                }))
                .id(Id::from(format!("product-slider-{field}")))
                .width(Length::Fixed(180.0)),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            wrap_autoui_box(r.into(), &box_style)
        }
        "progress" | "progress_bar" => {
            let field = node.bind_field.as_deref().unwrap_or("@todos.ratio");
            let val = if let Some(timer_id) = field
                .strip_prefix("@timer.")
                .and_then(|rest| rest.strip_suffix(".ratio"))
            {
                app_data.timer_ratio(timer_id)
            } else if let Some(list_expr) = field.strip_prefix('@') {
                let list_name = list_expr.split('.').next().unwrap_or("todos");
                app_data.completion_ratio(list_name)
            } else {
                let min_v = node.min_val.unwrap_or(0.0);
                let max_v = node.max_val.unwrap_or(1.0).max(min_v + 0.001);
                ((app_data.get_f32(field, 0.5) - min_v) / (max_v - min_v)).clamp(0.0, 1.0)
            };
            let pct = (val * 100.0).round() as u32;
            let label = node.label.as_deref().unwrap_or("Progress");
            let r = row![
                text(format!("{label}: {pct}%")).size(12),
                container(progress_bar(0.0..=1.0, val).girth(10.0)).width(Length::Fixed(150.0)),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            wrap_autoui_box(r.into(), &box_style)
        }
        "image" => {
            if let Some(handle) = resolve_product_sprite(node.src.as_deref(), sprites) {
                wrap_autoui_box(
                    iced_image(handle.clone())
                        .width(Length::Fixed(32.0))
                        .height(Length::Fixed(32.0))
                        .into(),
                    &box_style,
                )
            } else {
                let fallback = node.label.clone().unwrap_or_else(|| "[img]".to_string());
                wrap_autoui_box(text(fallback).size(12).into(), &box_style)
            }
        }
        "text" => {
            let raw = node
                .label
                .as_ref()
                .filter(|s| s.contains("#{") || s.contains("${"))
                .cloned()
                .or_else(|| node.text_index.and_then(|idx| texts.get(idx)).cloned())
                .or_else(|| node.label.clone())
                .unwrap_or_default();
            let display = app_data.interpolate_template(&raw);
            let mut txt = text(display).size(box_style.text_size.unwrap_or(15.0));
            if let Some(c) = box_style.text_color {
                txt = txt.color(c);
            }
            wrap_autoui_box(txt.into(), &box_style)
        }
        "input" | "text_input" => {
            let field_key = node
                .bind_field
                .clone()
                .or_else(|| node.label.clone())
                .unwrap_or_else(|| node.member_path.join("."));
            let placeholder = node
                .placeholder
                .as_deref()
                .or(node.label.as_deref())
                .unwrap_or("Enter text...");
            let current = drafts
                .get(&field_key)
                .or_else(|| node.bind_field.as_ref().and_then(|f| states.get(f)))
                .map(String::as_str)
                .unwrap_or("");
            let id_key = format!("product-input-{field_key}");
            let t_in = tokens.clone();
            let submit_action = node.onclick_msg.clone().or_else(|| {
                (field_key == "new_task").then(|| "@list:add:todos:new_task:new_tag".to_string())
            });
            let mut ti = text_input(placeholder, current)
                .on_input(move |v| ProductMsg::InputChanged(field_key.clone(), v))
                .style(move |_, status| t_in.text_input_style(status))
                .padding(6)
                .size(box_style.text_size.unwrap_or(14.0));
            if let Some(sub) = submit_action {
                let sub_msg = if sub.starts_with('@') {
                    ProductMsg::AppAction(sub)
                } else {
                    ProductMsg::Interact(sub)
                };
                ti = ti.on_submit(sub_msg);
            }
            container(ti)
                .id(Id::from(id_key))
                .width(Length::Fill)
                .into()
        }
        "button" => {
            let msg = node
                .onclick_msg
                .clone()
                .or_else(|| node.label.clone())
                .unwrap_or_else(|| "Interact".to_string());
            let label = node.label.clone().unwrap_or_else(|| msg.clone());
            let bs = box_style.clone();
            let t_btn = tokens.clone();
            let on_press_msg = if msg.starts_with('@') {
                ProductMsg::AppAction(msg.clone())
            } else {
                ProductMsg::Interact(msg.clone())
            };
            let btn = button(text(label).size(bs.text_size.unwrap_or(14.0)))
                .on_press(on_press_msg)
                .style(move |_, status| {
                    if bs.bg.is_some() || bs.text_color.is_some() || bs.radius.is_some() {
                        let base_bg = bs.bg.unwrap_or(t_btn.primary);
                        let bg = match status {
                            button::Status::Hovered => Color::from_rgba(
                                (base_bg.r + 0.08).min(1.0),
                                (base_bg.g + 0.08).min(1.0),
                                (base_bg.b + 0.08).min(1.0),
                                base_bg.a,
                            ),
                            button::Status::Pressed => Color::from_rgba(
                                base_bg.r * 0.85,
                                base_bg.g * 0.85,
                                base_bg.b * 0.85,
                                base_bg.a,
                            ),
                            _ => base_bg,
                        };
                        button::Style {
                            background: Some(Background::Color(bg)),
                            text_color: bs.text_color.unwrap_or_else(|| contrast_fg_on(base_bg)),
                            border: Border {
                                color: bs.border_color.unwrap_or(t_btn.border),
                                width: bs.border_width.unwrap_or(1.0),
                                radius: bs.radius.unwrap_or(6.0).into(),
                            },
                            ..Default::default()
                        }
                    } else {
                        t_btn.button_primary_style(status)
                    }
                });
            container(btn)
                .id(Id::from(format!("product-btn-{msg}")))
                .into()
        }
        _ => {
            if node.children.is_empty() {
                let fallback = node.label.clone().unwrap_or_default();
                let mut txt = text(fallback).size(box_style.text_size.unwrap_or(14.0));
                if let Some(c) = box_style.text_color {
                    txt = txt.color(c);
                }
                wrap_autoui_box(txt.into(), &box_style)
            } else {
                let mut c = column![].spacing(box_style.gap.unwrap_or(6.0));
                for child in &node.children {
                    c = c.push(render_product_node(
                        child, texts, states, drafts, app_data, sprites, tokens,
                    ));
                }
                wrap_autoui_box(c.into(), &box_style)
            }
        }
    }
}

impl SurfaceUi for ProductSurfaceUi {
    type Message = ProductMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        if self.profile == ProjectProfileKind::View3d {
            if self.hud_visible {
                return container(Space::new().width(Length::Fill).height(Length::Fill))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into();
            }
            let tokens = ResolvedThemeTokens::resolve(&self.theme_family, &self.theme_mode);
            let mut top_row = row![].spacing(10).align_y(Alignment::Start);
            if let Some(hud) = &self.play_hud_line {
                let t_hud = tokens.clone();
                top_row = top_row.push(
                    container(
                        container(text(hud).size(12).color(Color::from_rgb(0.95, 0.97, 1.0)))
                            .padding([6, 12])
                            .style(move |_| iced::widget::container::Style {
                                background: Some(Background::Color(Color::from_rgba(
                                    0.06, 0.08, 0.12, 0.88,
                                ))),
                                border: Border {
                                    color: t_hud.primary,
                                    width: 1.5,
                                    radius: 6.0.into(),
                                },
                                ..Default::default()
                            }),
                    )
                    .id(Id::from("play-3d-hud")),
                );
            }
            top_row = top_row.push(Space::new().width(Length::Fill));
            if let Some(dbg) = self.play_debug.as_ref().filter(|d| d.enabled) {
                let mut dbg_col = column![
                    text(format!(
                        "DEBUG 3D · {:.0} FPS ({:.1} ms)",
                        dbg.fps, dbg.frame_ms
                    ))
                    .size(11)
                    .color(Color::from_rgb(0.55, 0.95, 0.72)),
                    text(format!(
                        "Pos XZ: ({:.1}, {:.1}) · Ground: {} · Steps: {}",
                        dbg.world_pos[0], dbg.world_pos[1], dbg.grounded, dbg.step_count
                    ))
                    .size(10)
                    .color(Color::from_rgb(0.88, 0.92, 0.98)),
                    text(format!(
                        "Vel XZ: ({:.1}, {:.1}) · Colliders: {}",
                        dbg.velocity[0],
                        dbg.velocity[1],
                        dbg.collider_boxes.len()
                    ))
                    .size(10)
                    .color(Color::from_rgb(0.76, 0.84, 0.96)),
                ]
                .spacing(3);
                if !dbg.recent_events.is_empty() {
                    dbg_col = dbg_col.push(
                        text(format!("Events: {}", dbg.recent_events.join(" | ")))
                            .size(10)
                            .color(Color::from_rgb(0.98, 0.82, 0.45)),
                    );
                }
                top_row = top_row.push(
                    container(container(dbg_col).padding([8, 12]).style(move |_| {
                        iced::widget::container::Style {
                            background: Some(Background::Color(Color::from_rgba(
                                0.06, 0.08, 0.12, 0.90,
                            ))),
                            border: Border {
                                color: Color::from_rgb(0.32, 0.82, 0.56),
                                width: 1.5,
                                radius: 6.0.into(),
                            },
                            ..Default::default()
                        }
                    }))
                    .id(Id::from("play-3d-debug")),
                );
            }
            let col = if let Some((banner_text, is_victory)) = &self.play_3d_banner {
                let is_win = *is_victory;
                let banner = container(
                    container(
                        text(banner_text)
                            .size(18)
                            .color(Color::from_rgb(0.98, 0.99, 1.0)),
                    )
                    .padding([12, 22])
                    .style(move |_| iced::widget::container::Style {
                        background: Some(Background::Color(Color::from_rgba(
                            0.05, 0.07, 0.11, 0.92,
                        ))),
                        border: Border {
                            color: if is_win {
                                Color::from_rgb(0.28, 0.92, 0.56)
                            } else {
                                Color::from_rgb(0.96, 0.34, 0.32)
                            },
                            width: 2.0,
                            radius: 8.0.into(),
                        },
                        ..Default::default()
                    }),
                )
                .id(Id::from("play-3d-banner"));
                column![
                    top_row,
                    container(banner)
                        .width(Length::Fill)
                        .padding(14)
                        .align_x(iced::alignment::Horizontal::Center),
                    Space::new().width(Length::Fill).height(Length::Fill),
                ]
                .width(Length::Fill)
                .height(Length::Fill)
            } else {
                column![
                    top_row,
                    Space::new().width(Length::Fill).height(Length::Fill)
                ]
                .width(Length::Fill)
                .height(Length::Fill)
            };
            return container(col)
                .padding(12)
                .width(Length::Fill)
                .height(Length::Fill)
                .into();
        }
        if self.profile == ProjectProfileKind::Scene2D {
            return container(
                canvas::Canvas::new(Canvas2dProgram {
                    shapes: self.scene_shapes.clone(),
                    viewport: self.viewport,
                    selected_instance: self.selected_instance.clone(),
                    show_gizmo: self.show_gizmo,
                    gizmo_preview_pos: self.gizmo_preview_pos.clone(),
                    accent_rgb: self.accent_rgb,
                    sprites: self.sprite_handles.clone(),
                    actor_sprite_override: self.actor_sprite_override.clone(),
                    tilemap: self.tilemap.clone(),
                    tileset: self.tileset.clone(),
                    show_tile_grid: self.tilemap_paint_active && self.hud_visible,
                    play_hud_line: if !self.hud_visible {
                        self.play_hud_line.clone()
                    } else {
                        None
                    },
                    fx_lighting: self.fx_lighting.clone(),
                    fx_particles: self.fx_particles.clone(),
                    gameplay_draw: if !self.hud_visible {
                        self.gameplay_draw.clone()
                    } else {
                        None
                    },
                    debug_overlay: if !self.hud_visible {
                        self.play_debug.clone()
                    } else {
                        None
                    },
                })
                .width(Length::Fill)
                .height(Length::Fill),
            )
            .id(Id::from("product-canvas"))
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        }

        let prod_tokens =
            ResolvedThemeTokens::product_default(Some(&self.theme_family), Some(&self.theme_mode));
        let banner_bg = if self.accent_name.is_empty() || self.accent_name == "blue" {
            prod_tokens.primary
        } else {
            Color::from_rgb(self.accent_rgb[0], self.accent_rgb[1], self.accent_rgb[2])
        };
        let banner_fg = contrast_fg_on(banner_bg);
        let mut live_card_col = column![text("Live Product View")
            .size(13)
            .color(prod_tokens.muted_foreground)]
        .spacing(8);
        if self.view_tree.is_empty() {
            live_card_col = live_card_col.push(
                text(if self.texts.is_empty() {
                    "(no rendered text nodes)".to_string()
                } else {
                    self.texts.join("  |  ")
                })
                .size(16)
                .color(prod_tokens.card_foreground),
            );
        } else {
            for node in &self.view_tree {
                live_card_col = live_card_col.push(render_product_node(
                    node,
                    &self.texts,
                    &self.states,
                    &self.input_drafts,
                    &self.app_data,
                    &self.sprite_handles,
                    &prod_tokens,
                ));
            }
            if !self.texts.is_empty() {
                let state_line = self.app_data.interpolate_template(&self.texts.join(" | "));
                live_card_col = live_card_col.push(
                    text(format!("State: {state_line}"))
                        .size(12)
                        .color(prod_tokens.muted_foreground),
                );
            }
        }

        let pt_banner = prod_tokens.clone();
        let pt_card = prod_tokens.clone();
        let mut body = column![
            container(
                row![
                    text(format!("{}  ({})", self.project_title, self.revision_label))
                        .size(22)
                        .color(banner_fg),
                    text(format!(
                        "Theme: {} ({})",
                        prod_tokens.family.as_str(),
                        prod_tokens.mode.as_str()
                    ))
                    .size(13)
                    .color(banner_fg),
                ]
                .spacing(16)
                .align_y(Alignment::Center),
            )
            .padding(18)
            .width(Length::Fill)
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Color(banner_bg)),
                text_color: Some(banner_fg),
                border: Border {
                    color: pt_banner.border,
                    width: 1.5,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
            container(live_card_col)
                .id(Id::from("product-canvas"))
                .padding(14)
                .width(Length::Fill)
                .style(move |_| pt_card.surface_card()),
        ]
        .spacing(12);

        if let Some(selected) = &self.selected_node {
            let pt_sel = prod_tokens.clone();
            body = body.push(
                container(text(format!("Edit Highlight: {selected}")).size(14))
                    .padding(10)
                    .width(Length::Fill)
                    .style(move |_| pt_sel.surface_muted_banner(pt_sel.warning)),
            );
        }

        if !tree_has_buttons(&self.view_tree) {
            let evt_name = self
                .primary_event
                .clone()
                .unwrap_or_else(|| "Interact".to_string());
            let pt_btn = prod_tokens.clone();
            body = body.push(
                container(
                    button(text(format!(
                        "{} (actions: {})",
                        evt_name, self.interaction_count
                    )))
                    .on_press(ProductMsg::Interact(evt_name.clone()))
                    .style(move |_, status| pt_btn.button_primary_style(status)),
                )
                .id(Id::from("product-primary-action")),
            );
        }

        let pt_root = prod_tokens.clone();
        let left_pad = if self.hud_visible && self.workbench_open {
            304.0
        } else {
            24.0
        };
        let right_pad = if self.hud_visible && self.inspector_visible {
            336.0
        } else {
            24.0
        };
        let content: SurfaceElement<'_, Self::Message> = container(body)
            .padding(iced::Padding {
                top: 56.0,
                right: right_pad,
                bottom: 56.0,
                left: left_pad,
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| iced::widget::container::Style {
                text_color: Some(pt_root.foreground),
                ..Default::default()
            })
            .into();
        themer(Some(prod_tokens.iced_theme()), content).into()
    }

    fn update(&mut self, message: Self::Message) {
        match message {
            ProductMsg::Interact(evt) => {
                self.pending_clicked = Some(evt);
            }
            ProductMsg::InputChanged(field, val) => {
                self.input_drafts.insert(field.clone(), val.clone());
                self.states.insert(field.clone(), val.clone());
                self.app_data.set_str(&field, &val);
                self.pending_input = Some((field, val));
            }
            ProductMsg::AppAction(act) => {
                self.pending_app_action = Some(act);
            }
            ProductMsg::ToggleBool(field, val) => {
                self.pending_bool = Some((field, val));
            }
            ProductMsg::SliderChanged(field, val) => {
                self.pending_slider = Some((field, val));
            }
            ProductMsg::SelectChanged(field, val) => {
                self.pending_select = Some((field, val));
            }
        }
    }

    fn background(&self) -> Color {
        if self.profile == ProjectProfileKind::Scene2D {
            Color::from_rgb(0.11, 0.13, 0.17)
        } else if self.profile == ProjectProfileKind::View3d {
            Color::TRANSPARENT
        } else {
            ResolvedThemeTokens::product_default(Some(&self.theme_family), Some(&self.theme_mode))
                .background
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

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

/// Commands emitted by clicking interactive Studio overlay controls.
#[derive(Clone, Debug)]
pub enum StudioOverlayMsg {
    SetMode(InteractionMode),
    CycleThemeFamily,
    ToggleThemeMode,
    SelectThemeFamily(String),
    SelectThemeMode(String),
    SetTheme { family: String, mode: String },
    ToggleInspector,
    ToggleSettingsModal,
    CloseSettingsModal,
    AcceptPreview,
    ExportAc,
    ExportA2r,
    ConfirmReset,
    CancelReset,
    ReturnHome,
    Undo,
    Redo,
    InspectorDraftChanged(usize, String),
    ApplyInspectorField(usize),
    AiPromptChanged(String),
    SetAiScopeTier(ScopeTier),
    AskAi,
    CancelAi,
    AcceptAiProposal,
    RejectAiProposal,
    ConfirmScope,
    FallbackSingleScope,
    CancelScope,
    TriggerSlot(usize),
    UseSlotRecommendation(usize),
    DeferSlot(usize),
    AcceptSlotProposal(usize),
    ToggleWorkbench,
    SelectWorkbenchTab(WorkbenchTab),
    SelectWorkbenchFile(usize),
    SourceEditorChanged(String),
    SourceEditorAction(text_editor::Action),
    SourceEditorSave,
    SourceEditorRevert,
    JumpToDiagnostic(usize),
    AskAiFixDiagnostics,
    SelectHierarchyNode(usize),
    MemoryNewDraftChanged(String),
    AddMemoryEntry,
    MemoryEntryDraftChanged(usize, String),
    SaveMemoryEntry(usize),
    DeleteMemoryEntry(usize),
    RenameModuleChanged(String),
    RenameOldChanged(String),
    RenameNewChanged(String),
    PreviewCrossFileRename,
    ApplyCrossFileRename,
    AssetSourceChanged(String),
    BrowseAssetFile,
    AssetKindChanged(AssetKind),
    AssetRelPathChanged(String),
    AssetLicenseChanged(String),
    ImportAsset,
    UndoLastAsset,
    AuditionAsset(usize),
    InsertGlbAsset(usize),
    ToggleExportModal,
    CloseExportModal,
    ExportNameChanged(String),
    ExportDirChanged(String),
    BrowseExportDir,
    ExportBackendSelected(OutputBackend),
    BuildExportBundle,
    CancelExport,
    OpenExportDir,
    ToggleStudiosMenu,
    CloseStudiosMenu,
    OpenTileSetStudio,
    CloseTileSetStudio,
    ToggleTileMapPaint,
    CloseTileMapPaint,
    SetTileTool(TileTool),
    SelectTileId(u32),
    SelectTileTerrain(u8),
    SelectTileLayer(usize),
    SetTileGridSize(u32),
    SetAutoTileMode(AutoTileMode),
    SetMotionMode2d(MotionMode2d),
    ToggleSelectedTileSolid,
    TileMapUndo,
    TileMapRedo,
    SaveTileSet,
    SaveTileMap,
    OpenAnimStudio,
    CloseAnimStudio,
    AnimTogglePlay,
    AnimPrevFrame,
    AnimNextFrame,
    AnimToggleOnion,
    AnimSetSpeed(f32),
    AnimSetSliceGrid(u32, u32),
    AnimSelectClip(usize),
    AnimSetAiFrames(usize),
    AnimAiPromptChanged(String),
    AnimGenerateAiKeyframes,
    SaveAnimDoc,
    OpenCharFoundry,
    CloseCharFoundry,
    OpenWardrobeStudio,
    CloseWardrobeStudio,
    CharRandomize,
    CharStepSeed(i64),
    CharCycleFace,
    CharCycleHair,
    CharSetSkin(u8),
    CharSetHairColor(u8),
    CharSetEyeColor(u8),
    CharSetBodyBuild(u8),
    CharAdjustHeight(f32),
    CharCycleFacing,
    CharStepFrame,
    CharBatchNpcs,
    CharSelectChar(String),
    SaveCharStudio,
    GearSelectSlot(GearSlot),
    GearEquipIndex(usize),
    GearUnequipSlot,
    GearPromptChanged(String),
    GearGenerate,
    GearSetTint(usize),
    GearAdjustStat(&'static str, i32),
    GearCycleQuality,
    SaveWardrobeStudio,
    OpenRigStudio,
    CloseRigStudio,
    RigSelectBone(usize),
    RigSetTool(RigTool),
    RigToggleWeights,
    RigRotateBone(f32),
    RigResizeBone(f32),
    RigPaintWeightCenter,
    RigResetPose,
    RigSetSolver(RigIkSolver),
    RigSetChain(&'static str),
    RigNudgeIk(f32, f32),
    RigSolveIk,
    RigRecordKeyframe,
    RigTogglePlay,
    RigStepClip,
    RigBakeToAnim,
    SaveRigStudio,
    OpenFxStudio,
    CloseFxStudio,
    FxSetPreset(Fx2dPresetKind),
    FxSetTimeOfDay(f32),
    FxToggleAmbient,
    FxToggleDayNightAuto,
    FxAddTorch,
    FxClearExtraLights,
    FxStepPreview,
    SaveFxStudio,
    OpenInputMapStudio,
    CloseInputMapStudio,
    InputSelectAction(String),
    InputRebindTextChanged(String),
    InputApplyRebind,
    AudioToggleMute,
    AudioTestEvent(String),
    SaveInputAudioStudio,
    OpenGameplay3dStudio,
    CloseGameplay3dStudio,
    Gameplay3dAddCrystal,
    Gameplay3dRemoveCrystal,
    Gameplay3dSetAtmosphere(Atmosphere3dPreset),
    Gameplay3dCycleMaxHp,
    Gameplay3dAdjustHazardSpeed(f32),
    SaveGameplay3dStudio,
    TogglePlayDebug,
}

/// Cloneable wrapper holding Iced `text_editor::Content` synchronized with `workbench.editor_buffer`.
pub struct SourceEditorContent(pub text_editor::Content<iced_wgpu::Renderer>);

impl Default for SourceEditorContent {
    fn default() -> Self {
        Self(text_editor::Content::new())
    }
}

impl Clone for SourceEditorContent {
    fn clone(&self) -> Self {
        Self(text_editor::Content::with_text(&self.0.text()))
    }
}

impl std::fmt::Debug for SourceEditorContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SourceEditorContent")
            .field(&self.0.text().len())
            .finish()
    }
}

/// Transparent Studio creation HUD composited above the product surface in Create/Edit modes.
#[derive(Clone, Debug)]
pub struct StudioOverlayUi {
    pub mode: InteractionMode,
    pub theme_family: String,
    pub theme_mode: String,
    pub selected_summary: String,
    pub inspector_properties: Vec<(String, String)>,
    pub authoring: AuthoringUiState,
    pub workbench: WorkbenchUiState,
    pub source_editor: SourceEditorContent,
    pub export_modal: ExportModalState,
    pub export_status: String,
    pub inspector_open: bool,
    pub settings_open: bool,
    pub studios_menu_open: bool,
    pub tilemap: TileMapEditorState,
    pub anim_studio: SpriteAnimStudioState,
    pub char_studio: CharacterStudioState,
    pub rig_studio: RigStudioState,
    pub fx_studio: FxInputStudioState,
    pub gameplay3d_studio: Gameplay3dStudioState,
    pub has_selection: bool,
    pub has_pending_preview: bool,
    pub is_view3d: bool,
    pub needs_reset_confirm: bool,
    pub return_home_requested: bool,
    pub pending_msg: Option<StudioOverlayMsg>,
    pub pending_msgs: Vec<StudioOverlayMsg>,
}

impl Default for StudioOverlayUi {
    fn default() -> Self {
        Self {
            mode: InteractionMode::Create,
            theme_family: "stella".to_string(),
            theme_mode: "dark".to_string(),
            selected_summary: "No selection".to_string(),
            inspector_properties: Vec::new(),
            authoring: AuthoringUiState::default(),
            workbench: WorkbenchUiState::default(),
            source_editor: SourceEditorContent::default(),
            export_modal: ExportModalState::default(),
            export_status: String::new(),
            inspector_open: false,
            settings_open: false,
            studios_menu_open: false,
            tilemap: TileMapEditorState::default(),
            anim_studio: SpriteAnimStudioState::default(),
            char_studio: CharacterStudioState::default(),
            rig_studio: RigStudioState::default(),
            fx_studio: FxInputStudioState::default(),
            gameplay3d_studio: Gameplay3dStudioState::default(),
            has_selection: false,
            has_pending_preview: false,
            is_view3d: false,
            needs_reset_confirm: false,
            return_home_requested: false,
            pending_msg: None,
            pending_msgs: Vec::new(),
        }
    }
}

impl StudioOverlayUi {
    pub fn overlay_widget_ids() -> [&'static str; 8] {
        [
            "return-home",
            "mode-create",
            "mode-edit",
            "mode-play",
            "mode-pick",
            "accept-preview",
            "export-ac",
            "export-a2r",
        ]
    }

    pub fn sync_from_session(&mut self, session: &ForgeAppSession) {
        self.mode = session.dispatcher.mode;
        self.is_view3d = session.live.profile == ProjectProfileKind::View3d;
        self.selected_summary = session
            .selection
            .as_ref()
            .and_then(|s| s.source_key.as_ref().map(SourceKey::canonical))
            .unwrap_or_else(|| "No selection".to_string());
        self.inspector_properties = session
            .inspector
            .as_ref()
            .map(|ins| {
                ins.properties
                    .iter()
                    .map(|p| (p.label.clone(), p.value_text.clone()))
                    .collect()
            })
            .unwrap_or_default();
        self.needs_reset_confirm = session.pending_reset.is_some();
        self.has_selection = session.selection.is_some();
        self.has_pending_preview = session.candidate.is_some();
    }

    pub fn inspector_visible(&self) -> bool {
        self.inspector_open
            || self.mode == InteractionMode::Edit
            || self.has_selection
            || self.needs_reset_confirm
            || self.authoring.scope_modal.is_some()
    }
}

impl SurfaceUi for StudioOverlayUi {
    type Message = StudioOverlayMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let tokens = ResolvedThemeTokens::resolve(&self.theme_family, &self.theme_mode);
        let tb_btn = |label: String, msg: StudioOverlayMsg, active: bool, id_name: &'static str| {
            let t = tokens.clone();
            container(
                button(text(label).size(11))
                    .padding([5, 8])
                    .on_press(msg)
                    .style(move |_, status| t.button_tab_style(active, status)),
            )
            .id(Id::from(id_name))
        };
        let mut top_row = row![
            tb_btn(
                "Home".into(),
                StudioOverlayMsg::ReturnHome,
                false,
                "return-home"
            ),
            tb_btn(
                "Create".into(),
                StudioOverlayMsg::SetMode(InteractionMode::Create),
                self.mode == InteractionMode::Create,
                "mode-create"
            ),
            tb_btn(
                "Edit".into(),
                StudioOverlayMsg::SetMode(InteractionMode::Edit),
                self.mode == InteractionMode::Edit,
                "mode-edit"
            ),
            tb_btn(
                "Play".into(),
                StudioOverlayMsg::SetMode(InteractionMode::Play),
                self.mode == InteractionMode::Play,
                "mode-play"
            ),
            tb_btn("Undo".into(), StudioOverlayMsg::Undo, false, "action-undo"),
            tb_btn("Redo".into(), StudioOverlayMsg::Redo, false, "action-redo"),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if self.has_pending_preview || self.authoring.pending_proposal.is_some() {
            top_row = top_row.push(tb_btn(
                "Accept".into(),
                StudioOverlayMsg::AcceptPreview,
                false,
                "accept-preview",
            ));
        }

        top_row = top_row
            .push(container(text("")).width(Length::Fill))
            .push(tb_btn(
                "Tools".into(),
                StudioOverlayMsg::ToggleWorkbench,
                self.workbench.open,
                "workbench-toggle",
            ))
            .push(tb_btn(
                "Inspector".into(),
                StudioOverlayMsg::ToggleInspector,
                self.inspector_visible(),
                "inspector-toggle",
            ))
            .push(tb_btn(
                "Studios".into(),
                StudioOverlayMsg::ToggleStudiosMenu,
                self.studios_menu_open
                    || self.tilemap.tileset_modal_open
                    || self.anim_studio.modal_open
                    || self.char_studio.foundry_open
                    || self.char_studio.wardrobe_open
                    || self.rig_studio.modal_open
                    || self.fx_studio.fx_modal_open
                    || self.fx_studio.input_modal_open
                    || self.gameplay3d_studio.modal_open
                    || self.tilemap.active_paint,
                "studio-studios-toggle",
            ))
            .push(tb_btn(
                "Export".into(),
                StudioOverlayMsg::ToggleExportModal,
                self.export_modal.open,
                "export-bundle-toggle",
            ))
            .push(tb_btn(
                "Settings".into(),
                StudioOverlayMsg::ToggleSettingsModal,
                self.settings_open,
                "studio-settings-toggle",
            ));

        let top_bar = container(top_row)
            .id(Id::from("studio-toolbar"))
            .padding([6, 10])
            .width(Length::Fill)
            .style({
                let t = tokens.clone();
                move |_| t.surface_toolbar()
            });

        let mut inspector_col = column![
            text(format!("Mode: {}", StudioModeLabel::as_str(self.mode))).size(14),
            text(format!("Selected: {}", self.selected_summary))
                .size(12)
                .color(tokens.muted_foreground),
        ]
        .spacing(6);

        if self.authoring.fields.is_empty() {
            for (k, v) in self.inspector_properties.iter().take(4) {
                inspector_col = inspector_col.push(text(format!("{k} = {v}")).size(12));
            }
        } else {
            for (idx, field) in self.authoring.fields.iter().take(6).enumerate() {
                if field.editable {
                    let ti = tokens.clone();
                    let tb = tokens.clone();
                    inspector_col = inspector_col.push(
                        row![
                            text(&field.label)
                                .size(12)
                                .color(tokens.muted_foreground)
                                .width(Length::Fixed(78.0)),
                            container(
                                text_input(&field.value_text, &field.draft)
                                    .on_input(move |v| {
                                        StudioOverlayMsg::InspectorDraftChanged(idx, v)
                                    })
                                    .style(move |_, status| ti.text_input_style(status))
                                    .size(12),
                            )
                            .id(Id::from(format!("inspector-input-{idx}")))
                            .width(Length::Fill),
                            container(
                                button(text("Apply").size(11))
                                    .on_press(StudioOverlayMsg::ApplyInspectorField(idx))
                                    .style(move |_, status| tb.button_primary_style(status)),
                            )
                            .id(Id::from(format!("inspector-apply-{idx}"))),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    );
                } else {
                    inspector_col = inspector_col
                        .push(text(format!("{} = {}", field.label, field.value_text)).size(12));
                }
            }
        }

        if self.needs_reset_confirm {
            let t_yes = tokens.clone();
            let t_no = tokens.clone();
            inspector_col = inspector_col.push(
                row![
                    container(
                        button(text("Confirm Reset").size(12))
                            .on_press(StudioOverlayMsg::ConfirmReset)
                            .style(move |_, status| t_yes.button_destructive_style(status)),
                    )
                    .id(Id::from("confirm-reset")),
                    container(
                        button(text("Cancel").size(12))
                            .on_press(StudioOverlayMsg::CancelReset)
                            .style(move |_, status| t_no.button_secondary_style(status)),
                    )
                    .id(Id::from("cancel-reset")),
                ]
                .spacing(6),
            );
        }

        if !self.authoring.slots.is_empty() {
            inspector_col = inspector_col.push(text("Creation Slots").size(13));
            for (idx, slot) in self.authoring.slots.iter().take(3).enumerate() {
                let state_lbl = if slot.bound { "Bound" } else { "Unbound" };
                let mut slot_box = column![text(format!(
                    "{} ({state_lbl}) - {}",
                    slot.slot.action, slot.status
                ))
                .size(11)]
                .spacing(4);
                let ts1 = tokens.clone();
                let mut slot_btns = row![container(
                    button(text(if slot.bound { "Inspect" } else { "Trigger" }).size(11))
                        .on_press(StudioOverlayMsg::TriggerSlot(idx))
                        .style(move |_, status| ts1.button_secondary_style(status)),
                )
                .id(Id::from(format!("slot-trigger-{idx}")))]
                .spacing(4);
                if slot.question.is_some() {
                    let ts2 = tokens.clone();
                    let ts3 = tokens.clone();
                    slot_btns = slot_btns
                        .push(
                            container(
                                button(text("Recommend").size(11))
                                    .on_press(StudioOverlayMsg::UseSlotRecommendation(idx))
                                    .style(move |_, status| ts2.button_primary_style(status)),
                            )
                            .id(Id::from(format!("slot-recommend-{idx}"))),
                        )
                        .push(
                            container(
                                button(text("Defer").size(11))
                                    .on_press(StudioOverlayMsg::DeferSlot(idx))
                                    .style(move |_, status| ts3.button_secondary_style(status)),
                            )
                            .id(Id::from(format!("slot-defer-{idx}"))),
                        );
                }
                if slot.pending_job_id.is_some() {
                    let ts4 = tokens.clone();
                    slot_btns = slot_btns.push(
                        container(
                            button(text("Accept Slot").size(11))
                                .on_press(StudioOverlayMsg::AcceptSlotProposal(idx))
                                .style(move |_, status| ts4.button_primary_style(status)),
                        )
                        .id(Id::from(format!("slot-accept-{idx}"))),
                    );
                }
                slot_box = slot_box.push(slot_btns);
                inspector_col = inspector_col.push(slot_box);
            }
        }

        if !self.authoring.preferences.is_empty() {
            inspector_col = inspector_col.push(
                text(format!(
                    "Memory Prefs: {}",
                    self.authoring.preferences.len()
                ))
                .size(11)
                .color(tokens.muted_foreground),
            );
        }

        if !self.export_status.is_empty() {
            inspector_col =
                inspector_col.push(text(&self.export_status).size(12).color(tokens.info));
        }

        let drawer: Option<SurfaceElement<'_, Self::Message>> = if self.inspector_visible() {
            let t_insp = tokens.clone();
            Some(
                container(scrollable(inspector_col))
                    .id(Id::from("studio-inspector"))
                    .padding(10)
                    .width(Length::Fixed(310.0))
                    .style(move |_| t_insp.surface_panel())
                    .into(),
            )
        } else {
            None
        };

        let scope_btn = |tier: ScopeTier, label: &str, id_name: &'static str| {
            let active = self.authoring.ai_scope_tier == tier;
            let title = if active {
                format!("{label} *")
            } else {
                label.to_string()
            };
            let t = tokens.clone();
            container(
                button(text(title).size(11))
                    .on_press(StudioOverlayMsg::SetAiScopeTier(tier))
                    .style(move |_, status| t.button_tab_style(active, status)),
            )
            .id(Id::from(id_name))
        };

        let workspace_left: SurfaceElement<'_, Self::Message> = if let Some(modal) =
            &self.authoring.scope_modal
        {
            let tm1 = tokens.clone();
            let tm2 = tokens.clone();
            let tm3 = tokens.clone();
            let tm_pop = tokens.clone();
            let mut details = modal
                .preview
                .affected_keys
                .iter()
                .map(SourceKey::canonical)
                .collect::<Vec<_>>();
            details.extend(modal.preview.affected_files.iter().cloned());
            container(
                container(
                    column![
                        text("Scope Confirmation Required").size(15),
                        text(&modal.preview.description).size(12),
                        scrollable(
                            text(details.join("\n"))
                                .size(11)
                                .color(tokens.muted_foreground)
                        )
                        .height(Length::Fixed(88.0)),
                        text(
                            modal
                                .preview
                                .rule_summary
                                .as_deref()
                                .unwrap_or("Review impacted targets before running AI."),
                        )
                        .size(11),
                        row![
                            container(
                                button(text("Confirm Scope").size(12))
                                    .on_press(StudioOverlayMsg::ConfirmScope)
                                    .style(move |_, status| tm1.button_primary_style(status)),
                            )
                            .id(Id::from("scope-confirm-btn")),
                            container(
                                button(text("Fallback Single").size(12))
                                    .on_press_maybe(
                                        modal
                                            .single_fallback_key
                                            .as_ref()
                                            .map(|_| StudioOverlayMsg::FallbackSingleScope)
                                    )
                                    .style(move |_, status| tm2.button_secondary_style(status)),
                            )
                            .id(Id::from("scope-fallback-single-btn")),
                            container(
                                button(text("Cancel").size(12))
                                    .on_press(StudioOverlayMsg::CancelScope)
                                    .style(move |_, status| tm3.button_secondary_style(status)),
                            )
                            .id(Id::from("scope-cancel-btn")),
                        ]
                        .spacing(6),
                    ]
                    .spacing(8),
                )
                .padding(14)
                .width(Length::Fixed(420.0))
                .style(move |_| tm_pop.surface_popover()),
            )
            .id(Id::from("studio-scope-modal"))
            .width(Length::Fill)
            .center_x(Length::Fill)
            .into()
        } else if self.export_modal.open {
            let te_in1 = tokens.clone();
            let te_in2 = tokens.clone();
            let te_ac = tokens.clone();
            let te_a2r = tokens.clone();
            let te_br = tokens.clone();
            let te_pop = tokens.clone();
            let ac_act = self.export_modal.backend == OutputBackend::Ac;
            let a2r_act = self.export_modal.backend == OutputBackend::A2r;
            let te_qac = tokens.clone();
            let te_qa2r = tokens.clone();
            let mut modal_col = column![
                text("Export & Standalone Bundle").size(15),
                row![
                    text("Quick Target:")
                        .size(11)
                        .color(tokens.muted_foreground),
                    container(
                        button(text("Export AC").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::ExportAc)
                            .style(move |_, status| te_qac.button_tab_style(ac_act, status)),
                    )
                    .id(Id::from("export-ac")),
                    container(
                        button(text("Export A2R").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::ExportA2r)
                            .style(move |_, status| te_qa2r.button_tab_style(a2r_act, status)),
                    )
                    .id(Id::from("export-a2r")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text("Product Name").size(11).color(tokens.muted_foreground),
                container(
                    text_input("Product Name", &self.export_modal.product_name)
                        .on_input(StudioOverlayMsg::ExportNameChanged)
                        .style(move |_, status| te_in1.text_input_style(status))
                        .size(12),
                )
                .id(Id::from("export-name-input")),
                row![
                    container(
                        button(text(if ac_act { "AC Native *" } else { "AC Native" }).size(12))
                            .on_press(StudioOverlayMsg::ExportBackendSelected(OutputBackend::Ac))
                            .style(move |_, status| te_ac.button_tab_style(ac_act, status)),
                    )
                    .id(Id::from("export-backend-ac")),
                    container(
                        button(
                            text(if a2r_act {
                                "A2R Native *"
                            } else {
                                "A2R Native"
                            })
                            .size(12)
                        )
                        .on_press(StudioOverlayMsg::ExportBackendSelected(OutputBackend::A2r))
                        .style(move |_, status| te_a2r.button_tab_style(a2r_act, status)),
                    )
                    .id(Id::from("export-backend-a2r")),
                ]
                .spacing(6),
                text("Output Directory")
                    .size(11)
                    .color(tokens.muted_foreground),
                row![
                    container(
                        text_input("Output Directory", &self.export_modal.output_dir)
                            .on_input(StudioOverlayMsg::ExportDirChanged)
                            .style(move |_, status| te_in2.text_input_style(status))
                            .size(12),
                    )
                    .id(Id::from("export-dir-input"))
                    .width(Length::Fill),
                    container(
                        button(text("Browse...").size(11))
                            .on_press(StudioOverlayMsg::BrowseExportDir)
                            .style(move |_, status| te_br.button_secondary_style(status)),
                    )
                    .id(Id::from("export-browse-btn")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(6);

            if self.export_modal.gate_diagnostics.is_empty() {
                modal_col =
                    modal_col.push(text("Pre-export gate: PASS").size(11).color(tokens.success));
            } else {
                for diag in &self.export_modal.gate_diagnostics {
                    modal_col = modal_col.push(
                        text(format!("Gate Blocked: {diag}"))
                            .size(11)
                            .color(tokens.error),
                    );
                }
            }
            if self.export_modal.in_flight && !self.export_modal.job_stage.is_empty() {
                modal_col = modal_col.push(
                    text(format!("Stage: {}", self.export_modal.job_stage))
                        .size(11)
                        .color(tokens.info),
                );
            }
            if !self.export_modal.status.is_empty() {
                modal_col = modal_col.push(text(&self.export_modal.status).size(11));
            }
            if let Some(err) = &self.export_modal.last_error {
                modal_col =
                    modal_col.push(text(format!("Error: {err}")).size(11).color(tokens.error));
            }
            if let Some(verify_line) = &self.export_modal.last_verify_status {
                modal_col = modal_col.push(text(verify_line).size(11).color(tokens.success));
            }
            if let Some(exe) = &self.export_modal.last_built_exe {
                modal_col = modal_col.push(
                    text(format!("Output Exe: {}", exe.display()))
                        .size(11)
                        .color(tokens.success),
                );
            }

            let te_bld = tokens.clone();
            let te_cls = tokens.clone();
            let mut modal_btns = row![container(
                button(text("Build Bundle").size(12))
                    .on_press(StudioOverlayMsg::BuildExportBundle)
                    .style(move |_, status| te_bld.button_primary_style(status)),
            )
            .id(Id::from("export-build-btn"))]
            .spacing(8);
            if self.export_modal.last_built_exe.is_some() {
                let te_open = tokens.clone();
                modal_btns = modal_btns.push(
                    container(
                        button(text("Open Output Folder").size(12))
                            .on_press(StudioOverlayMsg::OpenExportDir)
                            .style(move |_, status| te_open.button_secondary_style(status)),
                    )
                    .id(Id::from("export-open-dir-btn")),
                );
            }
            if self.export_modal.in_flight {
                let te_can = tokens.clone();
                modal_btns = modal_btns.push(
                    container(
                        button(text("Cancel Export").size(12))
                            .on_press(StudioOverlayMsg::CancelExport)
                            .style(move |_, status| te_can.button_destructive_style(status)),
                    )
                    .id(Id::from("export-cancel-btn")),
                );
            }
            modal_btns = modal_btns.push(
                container(
                    button(text("Close").size(12))
                        .on_press(StudioOverlayMsg::CloseExportModal)
                        .style(move |_, status| te_cls.button_secondary_style(status)),
                )
                .id(Id::from("export-close-btn")),
            );
            modal_col = modal_col.push(modal_btns);

            container(
                container(modal_col)
                    .padding(14)
                    .width(Length::Fixed(460.0))
                    .style(move |_| te_pop.surface_popover()),
            )
            .id(Id::from("studio-export-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.settings_open {
            let active_family = ThemeFamily::from_name(&self.theme_family);
            let active_mode = ThemeMode::from_name(&self.theme_mode);
            let fam_btn = |fam_id: &'static str, label: &'static str| {
                let is_act = active_family == ThemeFamily::from_name(fam_id);
                let tf = tokens.clone();
                container(
                    button(text(label).size(12))
                        .padding([5, 10])
                        .on_press(StudioOverlayMsg::SelectThemeFamily(fam_id.to_string()))
                        .style(move |_, status| tf.button_tab_style(is_act, status)),
                )
                .id(Id::from(format!(
                    "studio-theme-family-{}",
                    fam_id.to_ascii_lowercase()
                )))
            };
            let mode_btn = |m_id: &'static str, label: &'static str| {
                let is_act = active_mode == ThemeMode::from_name(m_id);
                let tm = tokens.clone();
                container(
                    button(text(label).size(12))
                        .padding([5, 10])
                        .on_press(StudioOverlayMsg::SelectThemeMode(m_id.to_string()))
                        .style(move |_, status| tm.button_tab_style(is_act, status)),
                )
                .id(Id::from(format!("studio-theme-mode-{m_id}")))
            };
            let ts_close = tokens.clone();
            let ts_pop = tokens.clone();
            let modal_col = column![
                row![
                    text("Studio Settings").size(16),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Close").size(12))
                            .padding([5, 10])
                            .on_press(StudioOverlayMsg::CloseSettingsModal)
                            .style(move |_, status| ts_close.button_secondary_style(status)),
                    )
                    .id(Id::from("studio-settings-close")),
                ]
                .align_y(Alignment::Center),
                text("Appearance").size(12).color(tokens.muted_foreground),
                row![
                    text("Theme")
                        .size(12)
                        .color(tokens.muted_foreground)
                        .width(70),
                    fam_btn("stella", "Stella"),
                    fam_btn("Auto", "Auto"),
                    fam_btn("Solarized", "Solarized"),
                    fam_btn("scaffold", "Scaffold"),
                    fam_btn("zinc", "Zinc"),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    text("Mode")
                        .size(12)
                        .color(tokens.muted_foreground)
                        .width(70),
                    mode_btn("dark", "Dark"),
                    mode_btn("light", "Light"),
                    mode_btn("system", "System"),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text("AI Edit Scope")
                    .size(12)
                    .color(tokens.muted_foreground),
                row![
                    scope_btn(ScopeTier::SingleInstance, "Single", "ai-scope-single"),
                    scope_btn(ScopeTier::Collection, "Collection", "ai-scope-collection"),
                    scope_btn(ScopeTier::GeneratorRule, "Rule", "ai-scope-rule"),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text("Shortcuts: F5 Play/Stop · Ctrl+S Save · Ctrl+Z/Y Undo/Redo · F3 Debug · Esc Close")
                    .size(11)
                    .color(tokens.muted_foreground),
            ]
            .spacing(10);

            container(
                container(modal_col)
                    .padding(18)
                    .width(Length::Fixed(480.0))
                    .style(move |_| ts_pop.surface_popover()),
            )
            .id(Id::from("studio-settings-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.tilemap.tileset_modal_open {
            let tt_cls = tokens.clone();
            let tt_sv = tokens.clone();
            let tt_sol = tokens.clone();
            let tt_pop = tokens.clone();
            let size_btn = |px: u32, label: &'static str, id_name: &'static str| {
                let act = self.tilemap.tile_px == px;
                let tc = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::SetTileGridSize(px))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let mode_btn = |mode: AutoTileMode, label: &'static str, id_name: &'static str| {
                let act = self.tilemap.autotile_mode == mode;
                let tc = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::SetAutoTileMode(mode))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let phys_btn = |pm: MotionMode2d, label: &'static str, id_name: &'static str| {
                let act = self.tilemap.motion_mode == pm;
                let tc = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::SetMotionMode2d(pm))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let tile_btn = |tid: u32, label: &'static str, id_name: &'static str| {
                let act = self.tilemap.selected_tile_id == tid;
                let tc = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::SelectTileId(tid))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let is_solid = self.tilemap.selected_tile_solid();
            let modal_col = column![
                row![
                    text("TileSet Studio").size(16),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Close").size(12))
                            .padding([5, 10])
                            .on_press(StudioOverlayMsg::CloseTileSetStudio)
                            .style(move |_, status| tt_cls.button_secondary_style(status)),
                    )
                    .id(Id::from("tileset-close-btn")),
                ]
                .align_y(Alignment::Center),
                row![
                    text("Grid px:")
                        .size(12)
                        .color(tokens.muted_foreground)
                        .width(86),
                    size_btn(16, "16px", "tileset-size-16"),
                    size_btn(32, "32px", "tileset-size-32"),
                    size_btn(64, "64px", "tileset-size-64"),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    text("AutoTile:")
                        .size(12)
                        .color(tokens.muted_foreground)
                        .width(86),
                    mode_btn(
                        AutoTileMode::Cardinal4,
                        "Cardinal4",
                        "tileset-mode-cardinal4"
                    ),
                    mode_btn(AutoTileMode::Blob47, "Blob47", "tileset-mode-blob47"),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    text("Physics:")
                        .size(12)
                        .color(tokens.muted_foreground)
                        .width(86),
                    phys_btn(
                        MotionMode2d::Floating,
                        "TopDown",
                        "tileset-physics-floating"
                    ),
                    phys_btn(
                        MotionMode2d::Grounded,
                        "Platformer",
                        "tileset-physics-grounded"
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    text("Tile:")
                        .size(12)
                        .color(tokens.muted_foreground)
                        .width(86),
                    tile_btn(1, "#1 Grass", "tileset-tile-1"),
                    tile_btn(2, "#2 Floor", "tileset-tile-2"),
                    tile_btn(3, "#3 Water", "tileset-tile-3"),
                    tile_btn(4, "#4 Wall", "tileset-tile-4"),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    container(
                        button(text(if is_solid { "Solid: ON" } else { "Solid: OFF" }).size(12))
                            .padding([6, 12])
                            .on_press(StudioOverlayMsg::ToggleSelectedTileSolid)
                            .style(move |_, status| tt_sol.button_tab_style(is_solid, status)),
                    )
                    .id(Id::from("tileset-toggle-solid")),
                    container(
                        button(text("Save TileSet").size(12))
                            .padding([6, 14])
                            .on_press(StudioOverlayMsg::SaveTileSet)
                            .style(move |_, status| tt_sv.button_primary_style(status)),
                    )
                    .id(Id::from("tileset-save-btn")),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text(if self.tilemap.status.is_empty() {
                    "Configure grid size, AutoTile mode, and solid tile colliders."
                } else {
                    self.tilemap.status.as_str()
                })
                .size(11)
                .color(tokens.muted_foreground),
            ]
            .spacing(10);

            container(
                container(modal_col)
                    .padding(18)
                    .width(Length::Fixed(500.0))
                    .style(move |_| tt_pop.surface_popover()),
            )
            .id(Id::from("tileset-studio-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.anim_studio.modal_open {
            let am_cls = tokens.clone();
            let am_play = tokens.clone();
            let am_prev = tokens.clone();
            let am_next = tokens.clone();
            let am_on = tokens.clone();
            let am_gen = tokens.clone();
            let am_sv = tokens.clone();
            let am_pop = tokens.clone();

            let spd_btn = |spd: f32, label: &'static str, id_name: &'static str| {
                let act = (self.anim_studio.speed - spd).abs() < 0.05;
                let tc = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::AnimSetSpeed(spd))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let grid_btn = |cols: u32, rows: u32, label: &'static str, id_name: &'static str| {
                let act = self.anim_studio.grid_cols == cols && self.anim_studio.grid_rows == rows;
                let tc = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::AnimSetSliceGrid(cols, rows))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let fc_btn = |n: usize, label: &'static str, id_name: &'static str| {
                let act = self.anim_studio.ai_frame_count == n;
                let tc = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::AnimSetAiFrames(n))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };

            let clip_keys = self.anim_studio.doc.clip_keys();
            let mut clip_row = row![text("Clips:").size(11).color(tokens.muted_foreground)]
                .spacing(6)
                .align_y(Alignment::Center);
            for (idx, k) in clip_keys.iter().take(4).enumerate() {
                let act = *k == self.anim_studio.selected_clip;
                let tc = tokens.clone();
                let id_str = format!("anim-clip-{idx}");
                clip_row = clip_row.push(
                    container(
                        button(text(k.clone()).size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::AnimSelectClip(idx))
                            .style(move |_, status| tc.button_tab_style(act, status)),
                    )
                    .id(Id::from(id_str)),
                );
            }

            let cur_sample = self.anim_studio.current_sample();
            let frame_info = match cur_sample {
                Some(s) => format!(
                    "{} · Frame {}{}",
                    self.anim_studio.selected_clip,
                    s.frame_index + 1,
                    if s.flip_x { " (MirrorX)" } else { "" }
                ),
                None => self.anim_studio.selected_clip.clone(),
            };

            let mut modal_col = column![
                row![
                    text("Sprite Anim Studio").size(15),
                    container(text(frame_info).size(11).color(tokens.muted_foreground))
                        .padding([0, 8]),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Close").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::CloseAnimStudio)
                            .style(move |_, status| am_cls.button_secondary_style(status)),
                    )
                    .id(Id::from("anim-close-btn")),
                ]
                .align_y(Alignment::Center),
                canvas::Canvas::new(AnimPreviewCanvas::from_state(&self.anim_studio))
                    .width(Length::Fill)
                    .height(Length::Fixed(210.0)),
                row![
                    container(
                        button(
                            text(if self.anim_studio.playing {
                                "Pause"
                            } else {
                                "Play"
                            })
                            .size(11)
                        )
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::AnimTogglePlay)
                        .style(move |_, status| am_play
                            .button_tab_style(self.anim_studio.playing, status)),
                    )
                    .id(Id::from("anim-play-toggle")),
                    container(
                        button(text("<").size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::AnimPrevFrame)
                            .style(move |_, status| am_prev.button_secondary_style(status)),
                    )
                    .id(Id::from("anim-prev-frame")),
                    container(
                        button(text(">").size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::AnimNextFrame)
                            .style(move |_, status| am_next.button_secondary_style(status)),
                    )
                    .id(Id::from("anim-next-frame")),
                    container(
                        button(
                            text(if self.anim_studio.onion_skin {
                                "Onion: ON"
                            } else {
                                "Onion: OFF"
                            })
                            .size(11)
                        )
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::AnimToggleOnion)
                        .style(move |_, status| am_on
                            .button_tab_style(self.anim_studio.onion_skin, status)),
                    )
                    .id(Id::from("anim-onion-toggle")),
                    spd_btn(0.5, "0.5x", "anim-speed-05"),
                    spd_btn(1.0, "1.0x", "anim-speed-10"),
                    spd_btn(2.0, "2.0x", "anim-speed-20"),
                    grid_btn(4, 2, "Slice 4x2", "anim-slice-4x2"),
                    grid_btn(6, 1, "Slice 6x1", "anim-slice-6x1"),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                clip_row,
                row![
                    container(
                        text_input(
                            "Action prompt (e.g. Katana Slash 6 frames)",
                            &self.anim_studio.ai_prompt,
                        )
                        .on_input(StudioOverlayMsg::AnimAiPromptChanged)
                        .padding([5, 8])
                        .size(12)
                        .width(Length::Fill),
                    )
                    .width(Length::Fill)
                    .id(Id::from("anim-ai-prompt")),
                    fc_btn(4, "4f", "anim-frames-4"),
                    fc_btn(6, "6f", "anim-frames-6"),
                    fc_btn(8, "8f", "anim-frames-8"),
                    container(
                        button(text("AI Generate").size(11))
                            .padding([5, 10])
                            .on_press(StudioOverlayMsg::AnimGenerateAiKeyframes)
                            .style(move |_, status| am_gen.button_primary_style(status)),
                    )
                    .id(Id::from("anim-ai-generate")),
                    container(
                        button(text("Save").size(11))
                            .padding([5, 10])
                            .on_press(StudioOverlayMsg::SaveAnimDoc)
                            .style(move |_, status| am_sv.button_secondary_style(status)),
                    )
                    .id(Id::from("anim-save-btn")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(8);

            if !self.anim_studio.status.is_empty() {
                modal_col = modal_col.push(
                    text(&self.anim_studio.status)
                        .size(11)
                        .color(tokens.muted_foreground),
                );
            }

            container(
                container(modal_col)
                    .padding(16)
                    .width(Length::Fixed(680.0))
                    .style(move |_| am_pop.surface_popover()),
            )
            .id(Id::from("anim-studio-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.char_studio.foundry_open {
            let cf_pop = tokens.clone();
            let cf_cls = tokens.clone();
            let cf_wd = tokens.clone();
            let cf_turn = tokens.clone();
            let cf_step = tokens.clone();
            let cf_rand = tokens.clone();
            let cf_sp = tokens.clone();
            let cf_sn = tokens.clone();
            let cf_sv = tokens.clone();
            let cf_fc = tokens.clone();
            let cf_hr = tokens.clone();
            let cf_hd = tokens.clone();
            let cf_hi = tokens.clone();
            let cf_npc = tokens.clone();

            let app = &self.char_studio.char_doc.appearance;
            let header_info = format!(
                "{} | Seed #{} | {:?}",
                app.name, app.seed, self.char_studio.preview_facing
            );

            let skin_btn = |idx: u8| {
                let act = app.skin_tone == idx;
                let tc = tokens.clone();
                container(
                    button(text(format!("S{}", idx + 1)).size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::CharSetSkin(idx))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(format!("char-skin-{idx}")))
            };
            let hairc_btn = |idx: u8| {
                let act = app.hair_color == idx;
                let tc = tokens.clone();
                container(
                    button(text(format!("H{}", idx + 1)).size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::CharSetHairColor(idx))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(format!("char-hair-color-{idx}")))
            };
            let eye_btn = |idx: u8| {
                let act = app.eye_color == idx;
                let tc = tokens.clone();
                container(
                    button(text(format!("E{}", idx + 1)).size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::CharSetEyeColor(idx))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(format!("char-eye-{idx}")))
            };
            let build_btn = |idx: u8, label: &'static str| {
                let act = app.body_build == idx;
                let tc = tokens.clone();
                container(
                    button(text(label).size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::CharSetBodyBuild(idx))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(format!("char-build-{idx}")))
            };

            let mut npc_row = row![
                container(
                    button(text("Batch 4 NPCs").size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::CharBatchNpcs)
                        .style(move |_, status| cf_npc.button_primary_style(status)),
                )
                .id(Id::from("char-batch-npcs")),
                {
                    let act = self.char_studio.active_char_id == "hero";
                    let tc = tokens.clone();
                    container(
                        button(text("Hero").size(10))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::CharSelectChar("hero".into()))
                            .style(move |_, status| tc.button_tab_style(act, status)),
                    )
                    .id(Id::from("char-select-hero"))
                },
            ]
            .spacing(5)
            .align_y(Alignment::Center);

            for (idx, npc) in self.char_studio.npcs.iter().take(4).enumerate() {
                let act = self.char_studio.active_char_id == npc.id;
                let tc = tokens.clone();
                let nid = npc.id.clone();
                npc_row = npc_row.push(
                    container(
                        button(text(nid.clone()).size(10))
                            .padding([4, 7])
                            .on_press(StudioOverlayMsg::CharSelectChar(nid))
                            .style(move |_, status| tc.button_tab_style(act, status)),
                    )
                    .id(Id::from(format!("char-select-npc-{idx}"))),
                );
            }

            let left_col = column![
                canvas::Canvas::new(PaperDollPreviewCanvas::from_state(&self.char_studio))
                    .width(Length::Fixed(195.0))
                    .height(Length::Fixed(195.0)),
                row![
                    container(
                        button(text("Turn").size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::CharCycleFacing)
                            .style(move |_, status| cf_turn.button_secondary_style(status)),
                    )
                    .id(Id::from("char-turn")),
                    container(
                        button(text("Step").size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::CharStepFrame)
                            .style(move |_, status| cf_step.button_secondary_style(status)),
                    )
                    .id(Id::from("char-step-frame")),
                    container(
                        button(text("Randomize").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CharRandomize)
                            .style(move |_, status| cf_rand.button_primary_style(status)),
                    )
                    .id(Id::from("char-randomize")),
                ]
                .spacing(5),
            ]
            .spacing(8);

            let right_col = column![
                row![
                    container(
                        button(text("Seed -").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CharStepSeed(-1))
                            .style(move |_, status| cf_sp.button_secondary_style(status)),
                    )
                    .id(Id::from("char-seed-prev")),
                    container(
                        button(text("Seed +").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CharStepSeed(1))
                            .style(move |_, status| cf_sn.button_secondary_style(status)),
                    )
                    .id(Id::from("char-seed-next")),
                    container(
                        button(text("Save & Apply").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::SaveCharStudio)
                            .style(move |_, status| cf_sv.button_primary_style(status)),
                    )
                    .id(Id::from("char-save")),
                ]
                .spacing(6),
                row![
                    container(
                        button(text(format!("Face: {}", app.face_label())).size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CharCycleFace)
                            .style(move |_, status| cf_fc.button_secondary_style(status)),
                    )
                    .id(Id::from("char-face-next")),
                    container(
                        button(text(format!("Hair: {}", app.hair_label())).size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CharCycleHair)
                            .style(move |_, status| cf_hr.button_secondary_style(status)),
                    )
                    .id(Id::from("char-hair-next")),
                    build_btn(0, "Slim"),
                    build_btn(1, "Std"),
                    build_btn(2, "Stout"),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                row![
                    text("Skin:").size(11).color(tokens.muted_foreground),
                    skin_btn(0),
                    skin_btn(1),
                    skin_btn(2),
                    skin_btn(3),
                    skin_btn(4),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                row![
                    text("HairC:").size(11).color(tokens.muted_foreground),
                    hairc_btn(0),
                    hairc_btn(1),
                    hairc_btn(2),
                    hairc_btn(3),
                    hairc_btn(4),
                    hairc_btn(5),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                row![
                    text("Eyes:").size(11).color(tokens.muted_foreground),
                    eye_btn(0),
                    eye_btn(1),
                    eye_btn(2),
                    eye_btn(3),
                    eye_btn(4),
                    container(
                        button(text("H-").size(10))
                            .padding([4, 7])
                            .on_press(StudioOverlayMsg::CharAdjustHeight(-0.05))
                            .style(move |_, status| cf_hd.button_secondary_style(status)),
                    )
                    .id(Id::from("char-height-dec")),
                    container(
                        button(text("H+").size(10))
                            .padding([4, 7])
                            .on_press(StudioOverlayMsg::CharAdjustHeight(0.05))
                            .style(move |_, status| cf_hi.button_secondary_style(status)),
                    )
                    .id(Id::from("char-height-inc")),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                npc_row,
            ]
            .spacing(8)
            .width(Length::Fill);

            let modal_col = column![
                row![
                    text("Character Foundry").size(15),
                    container(text(header_info).size(11).color(tokens.muted_foreground))
                        .padding([0, 8]),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Wardrobe").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::OpenWardrobeStudio)
                            .style(move |_, status| cf_wd.button_secondary_style(status)),
                    )
                    .id(Id::from("char-to-wardrobe")),
                    container(
                        button(text("Close").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CloseCharFoundry)
                            .style(move |_, status| cf_cls.button_secondary_style(status)),
                    )
                    .id(Id::from("close-char-foundry")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![left_col, right_col].spacing(14),
                text(&self.char_studio.status)
                    .size(11)
                    .color(tokens.muted_foreground),
            ]
            .spacing(10);

            container(
                container(modal_col)
                    .padding(16)
                    .width(Length::Fixed(650.0))
                    .style(move |_| cf_pop.surface_popover()),
            )
            .id(Id::from("char-foundry-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.char_studio.wardrobe_open {
            let wd_pop = tokens.clone();
            let wd_cls = tokens.clone();
            let wd_fd = tokens.clone();
            let wd_un = tokens.clone();
            let wd_gen = tokens.clone();
            let wd_sv = tokens.clone();
            let wd_q = tokens.clone();
            let wd_ad = tokens.clone();
            let wd_ai = tokens.clone();
            let wd_dd = tokens.clone();
            let wd_di = tokens.clone();

            let totals = self.char_studio.total_stats();
            let stats_line = format!(
                "ATK {} | DEF {} | SPD {} | HP {} | CRIT {}%",
                totals.atk, totals.def, totals.spd, totals.hp, totals.crit_pct
            );

            let slot_btn = |slot: GearSlot, id_name: &'static str| {
                let act = self.char_studio.selected_slot == slot;
                let tc = tokens.clone();
                container(
                    button(text(slot.label()).size(11))
                        .padding([4, 9])
                        .on_press(StudioOverlayMsg::GearSelectSlot(slot))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };

            let equipped_id = self
                .char_studio
                .char_doc
                .equipped
                .get(&self.char_studio.selected_slot)
                .cloned();
            let slot_items = self
                .char_studio
                .registry
                .items_for_slot(self.char_studio.selected_slot);
            let mut items_col = column![].spacing(4);
            for (idx, item) in slot_items.iter().take(6).enumerate() {
                let is_eq = equipped_id.as_deref() == Some(item.item.id.as_str());
                let tc = tokens.clone();
                let label = format!(
                    "{} (ATK+{} DEF+{} SPD+{})",
                    item.item.name, item.stats.atk, item.stats.def, item.stats.spd
                );
                items_col = items_col.push(
                    container(
                        button(text(label).size(11))
                            .width(Length::Fill)
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::GearEquipIndex(idx))
                            .style(move |_, status| tc.button_tab_style(is_eq, status)),
                    )
                    .id(Id::from(format!("gear-item-{idx}"))),
                );
            }

            let mut tint_row = row![text("Tint:").size(11).color(tokens.muted_foreground)]
                .spacing(5)
                .align_y(Alignment::Center);
            for (idx, (tname, _rgba)) in GEAR_TINT_PALETTE.iter().enumerate() {
                let tc = tokens.clone();
                tint_row = tint_row.push(
                    container(
                        button(text(*tname).size(10))
                            .padding([4, 7])
                            .on_press(StudioOverlayMsg::GearSetTint(idx))
                            .style(move |_, status| tc.button_secondary_style(status)),
                    )
                    .id(Id::from(format!("gear-tint-{idx}"))),
                );
            }

            let eq_summary = self
                .char_studio
                .equipped_for_selected()
                .map(|it| format!("{} [{:?}]", it.item.name, it.quality))
                .unwrap_or_else(|| "Empty slot".to_string());

            let left_col = column![
                canvas::Canvas::new(PaperDollPreviewCanvas::from_state(&self.char_studio))
                    .width(Length::Fixed(185.0))
                    .height(Length::Fixed(185.0)),
                text(eq_summary).size(11).color(tokens.muted_foreground),
                row![
                    container(
                        button(text("ATK-").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::GearAdjustStat("atk", -2))
                            .style(move |_, status| wd_ad.button_secondary_style(status)),
                    )
                    .id(Id::from("gear-atk-dec")),
                    container(
                        button(text("ATK+").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::GearAdjustStat("atk", 2))
                            .style(move |_, status| wd_ai.button_secondary_style(status)),
                    )
                    .id(Id::from("gear-atk-inc")),
                    container(
                        button(text("DEF-").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::GearAdjustStat("def", -2))
                            .style(move |_, status| wd_dd.button_secondary_style(status)),
                    )
                    .id(Id::from("gear-def-dec")),
                    container(
                        button(text("DEF+").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::GearAdjustStat("def", 2))
                            .style(move |_, status| wd_di.button_secondary_style(status)),
                    )
                    .id(Id::from("gear-def-inc")),
                    container(
                        button(text("Tier").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::GearCycleQuality)
                            .style(move |_, status| wd_q.button_secondary_style(status)),
                    )
                    .id(Id::from("gear-quality-next")),
                ]
                .spacing(4),
            ]
            .spacing(6);

            let right_col = column![
                items_col,
                tint_row,
                row![
                    container(
                        text_input(
                            "Gear prompt (e.g. Frost Knight Helm)",
                            &self.char_studio.gear_prompt,
                        )
                        .on_input(StudioOverlayMsg::GearPromptChanged)
                        .padding([5, 8])
                        .size(12)
                        .width(Length::Fill),
                    )
                    .width(Length::Fill)
                    .id(Id::from("gear-gen-prompt")),
                    container(
                        button(text("Generate").size(11))
                            .padding([5, 10])
                            .on_press(StudioOverlayMsg::GearGenerate)
                            .style(move |_, status| wd_gen.button_primary_style(status)),
                    )
                    .id(Id::from("gear-generate")),
                    container(
                        button(text("Save & Apply").size(11))
                            .padding([5, 10])
                            .on_press(StudioOverlayMsg::SaveWardrobeStudio)
                            .style(move |_, status| wd_sv.button_secondary_style(status)),
                    )
                    .id(Id::from("gear-save")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(8)
            .width(Length::Fill);

            let modal_col = column![
                row![
                    text("Wardrobe & Gear Studio").size(15),
                    container(text(stats_line).size(11).color(tokens.muted_foreground))
                        .padding([0, 8]),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Foundry").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::OpenCharFoundry)
                            .style(move |_, status| wd_fd.button_secondary_style(status)),
                    )
                    .id(Id::from("wardrobe-to-foundry")),
                    container(
                        button(text("Close").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CloseWardrobeStudio)
                            .style(move |_, status| wd_cls.button_secondary_style(status)),
                    )
                    .id(Id::from("close-wardrobe-studio")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    slot_btn(GearSlot::Head, "gear-slot-head"),
                    slot_btn(GearSlot::Armor, "gear-slot-armor"),
                    slot_btn(GearSlot::Cape, "gear-slot-cape"),
                    slot_btn(GearSlot::MainHand, "gear-slot-mainhand"),
                    slot_btn(GearSlot::OffHand, "gear-slot-offhand"),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Unequip").size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::GearUnequipSlot)
                            .style(move |_, status| wd_un.button_secondary_style(status)),
                    )
                    .id(Id::from("gear-unequip-slot")),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
                row![left_col, right_col].spacing(14),
                text(&self.char_studio.status)
                    .size(11)
                    .color(tokens.muted_foreground),
            ]
            .spacing(8);

            container(
                container(modal_col)
                    .padding(16)
                    .width(Length::Fixed(700.0))
                    .style(move |_| wd_pop.surface_popover()),
            )
            .id(Id::from("wardrobe-studio-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.rig_studio.modal_open {
            let rg_pop = tokens.clone();
            let rg_cls = tokens.clone();
            let rg_sv = tokens.clone();
            let rg_rotd = tokens.clone();
            let rg_roti = tokens.clone();
            let rg_lend = tokens.clone();
            let rg_leni = tokens.clone();
            let rg_pw = tokens.clone();
            let rg_rst = tokens.clone();
            let rg_hm = tokens.clone();
            let rg_ik_l = tokens.clone();
            let rg_ik_r = tokens.clone();
            let rg_ik_u = tokens.clone();
            let rg_ik_d = tokens.clone();
            let rg_ik_s = tokens.clone();
            let rg_rk = tokens.clone();
            let rg_pl = tokens.clone();
            let rg_st = tokens.clone();
            let rg_bk = tokens.clone();

            let header_info = format!(
                "Bones: {} | {} | 2D err {:.2} | 3D err {:.3} | Keys {}",
                self.rig_studio.doc.skeleton.bones.len(),
                self.rig_studio.doc.ik_solver.label(),
                self.rig_studio.last_ik_err_2d,
                self.rig_studio.last_ik_err_3d,
                self.rig_studio.doc.keyframes.len()
            );

            let mut bone_list = column![text("Hierarchy").size(11).color(tokens.muted_foreground)]
                .spacing(3)
                .width(Length::Fixed(165.0));
            for (idx, bone) in self.rig_studio.doc.skeleton.bones.iter().enumerate() {
                let depth = self.rig_studio.doc.bone_depth(idx);
                let indent = "  ".repeat(depth);
                let act = self.rig_studio.selected_bone == idx;
                let tc = tokens.clone();
                bone_list = bone_list.push(
                    container(
                        button(text(format!("{indent}{}", bone.name)).size(10))
                            .width(Length::Fill)
                            .padding([3, 6])
                            .on_press(StudioOverlayMsg::RigSelectBone(idx))
                            .style(move |_, status| tc.button_tab_style(act, status)),
                    )
                    .id(Id::from(format!("rig-bone-{idx}"))),
                );
            }

            let tool_btn = |tool: RigTool, label: &'static str, id_name: &'static str| {
                let act = self.rig_studio.tool == tool;
                let tc = tokens.clone();
                container(
                    button(text(label).size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigSetTool(tool))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let solver_btn = |solver: RigIkSolver, label: &'static str, id_name: &'static str| {
                let act = self.rig_studio.doc.ik_solver == solver;
                let tc = tokens.clone();
                container(
                    button(text(label).size(10))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigSetSolver(solver))
                        .style(move |_, status| tc.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let chain_btn = |key: &'static str, label: &'static str, id_name: &'static str| {
                let tc = tokens.clone();
                container(
                    button(text(label).size(10))
                        .padding([4, 7])
                        .on_press(StudioOverlayMsg::RigSetChain(key))
                        .style(move |_, status| tc.button_secondary_style(status)),
                )
                .id(Id::from(id_name))
            };

            let center_col = column![
                row![
                    tool_btn(RigTool::Pose, "Pose", "rig-tool-pose"),
                    tool_btn(RigTool::WeightPaint, "Weights", "rig-tool-weight"),
                    tool_btn(RigTool::IkTarget, "IK Drag", "rig-tool-ik"),
                    container(
                        button(
                            text(if self.rig_studio.show_weights {
                                "Heatmap: ON"
                            } else {
                                "Heatmap"
                            })
                            .size(10)
                        )
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigToggleWeights)
                        .style(move |_, status| {
                            rg_hm.button_tab_style(self.rig_studio.show_weights, status)
                        }),
                    )
                    .id(Id::from("rig-toggle-weights")),
                ]
                .spacing(5),
                canvas::Canvas::new(RigEditorCanvas::from_state(&self.rig_studio))
                    .width(Length::Fill)
                    .height(Length::Fixed(230.0)),
                row![
                    container(
                        button(text("Rot-").size(10))
                            .padding([4, 7])
                            .on_press(StudioOverlayMsg::RigRotateBone(-0.22))
                            .style(move |_, status| rg_rotd.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-rot-dec")),
                    container(
                        button(text("Rot+").size(10))
                            .padding([4, 7])
                            .on_press(StudioOverlayMsg::RigRotateBone(0.22))
                            .style(move |_, status| rg_roti.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-rot-inc")),
                    container(
                        button(text("Len-").size(10))
                            .padding([4, 7])
                            .on_press(StudioOverlayMsg::RigResizeBone(-1.5))
                            .style(move |_, status| rg_lend.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-len-dec")),
                    container(
                        button(text("Len+").size(10))
                            .padding([4, 7])
                            .on_press(StudioOverlayMsg::RigResizeBone(1.5))
                            .style(move |_, status| rg_leni.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-len-inc")),
                    container(
                        button(text("Paint Wt").size(10))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::RigPaintWeightCenter)
                            .style(move |_, status| rg_pw.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-paint-weight")),
                    container(
                        button(text("Reset").size(10))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::RigResetPose)
                            .style(move |_, status| rg_rst.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-reset-pose")),
                ]
                .spacing(4),
                row![
                    text("IK:").size(11).color(tokens.muted_foreground),
                    solver_btn(RigIkSolver::TwoBone, "TwoBone", "rig-ik-twobone"),
                    solver_btn(RigIkSolver::Fabrik, "FABRIK", "rig-ik-fabrik"),
                    solver_btn(RigIkSolver::Ccd, "CCD", "rig-ik-ccd"),
                    chain_btn("arm_r", "Arm R", "rig-chain-arm-r"),
                    chain_btn("arm_l", "Arm L", "rig-chain-arm-l"),
                    chain_btn("spine_arm", "Spine+Arm", "rig-chain-spine-arm"),
                    chain_btn("leg_r", "Leg R", "rig-chain-leg-r"),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                row![
                    container(
                        button(text("IK L").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::RigNudgeIk(-3.0, 0.0))
                            .style(move |_, status| rg_ik_l.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-ik-left")),
                    container(
                        button(text("IK R").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::RigNudgeIk(3.0, 0.0))
                            .style(move |_, status| rg_ik_r.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-ik-right")),
                    container(
                        button(text("IK Up").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::RigNudgeIk(0.0, 3.0))
                            .style(move |_, status| rg_ik_u.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-ik-up")),
                    container(
                        button(text("IK Dn").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::RigNudgeIk(0.0, -3.0))
                            .style(move |_, status| rg_ik_d.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-ik-down")),
                    container(
                        button(text("Solve IK").size(10))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::RigSolveIk)
                            .style(move |_, status| rg_ik_s.button_primary_style(status)),
                    )
                    .id(Id::from("rig-solve-ik")),
                    container(
                        button(text("Record Key").size(10))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::RigRecordKeyframe)
                            .style(move |_, status| rg_rk.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-record-key")),
                    container(
                        button(
                            text(if self.rig_studio.playing_clip {
                                "Pause"
                            } else {
                                "Play"
                            })
                            .size(10)
                        )
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::RigTogglePlay)
                        .style(move |_, status| {
                            rg_pl.button_tab_style(self.rig_studio.playing_clip, status)
                        }),
                    )
                    .id(Id::from("rig-play-toggle")),
                    container(
                        button(text("Step").size(10))
                            .padding([4, 6])
                            .on_press(StudioOverlayMsg::RigStepClip)
                            .style(move |_, status| rg_st.button_secondary_style(status)),
                    )
                    .id(Id::from("rig-step-clip")),
                    container(
                        button(text("Bake Anim").size(10))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::RigBakeToAnim)
                            .style(move |_, status| rg_bk.button_primary_style(status)),
                    )
                    .id(Id::from("rig-bake-anim")),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            ]
            .spacing(6)
            .width(Length::Fill);

            let modal_col = column![
                row![
                    text("Rig & Skinning Studio").size(15),
                    container(text(header_info).size(11).color(tokens.muted_foreground))
                        .padding([0, 8]),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Save & Apply").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::SaveRigStudio)
                            .style(move |_, status| rg_sv.button_primary_style(status)),
                    )
                    .id(Id::from("rig-save")),
                    container(
                        button(text("Close").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CloseRigStudio)
                            .style(move |_, status| rg_cls.button_secondary_style(status)),
                    )
                    .id(Id::from("close-rig-studio")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![bone_list, center_col].spacing(12),
                text(&self.rig_studio.status)
                    .size(11)
                    .color(tokens.muted_foreground),
            ]
            .spacing(8);

            container(
                container(modal_col)
                    .padding(16)
                    .width(Length::Fixed(760.0))
                    .style(move |_| rg_pop.surface_popover()),
            )
            .id(Id::from("rig-studio-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.fx_studio.fx_modal_open {
            let fx_pop = tokens.clone();
            let fx_sv = tokens.clone();
            let fx_cls = tokens.clone();
            let fx_amb = tokens.clone();
            let fx_auto = tokens.clone();
            let fx_add = tokens.clone();
            let fx_clr = tokens.clone();
            let fx_step = tokens.clone();

            let mut preset_row_1 = row![].spacing(6);
            let mut preset_row_2 = row![].spacing(6);
            for (i, preset) in Fx2dPresetKind::all().iter().copied().enumerate() {
                let act = self.fx_studio.fx_doc.preset == preset;
                let tb = tokens.clone();
                let id_str = match preset {
                    Fx2dPresetKind::Fireflies => "fx-preset-fireflies",
                    Fx2dPresetKind::Rain => "fx-preset-rain",
                    Fx2dPresetKind::Snow => "fx-preset-snow",
                    Fx2dPresetKind::Petals => "fx-preset-petals",
                    Fx2dPresetKind::SoilBurst => "fx-preset-soil",
                    Fx2dPresetKind::WaterSplash => "fx-preset-water",
                    Fx2dPresetKind::None => "fx-preset-none",
                };
                let btn = container(
                    button(text(preset.label()).size(11))
                        .padding([5, 8])
                        .on_press(StudioOverlayMsg::FxSetPreset(preset))
                        .style(move |_, status| tb.button_tab_style(act, status)),
                )
                .id(Id::from(id_str));
                if i < 4 {
                    preset_row_1 = preset_row_1.push(btn);
                } else {
                    preset_row_2 = preset_row_2.push(btn);
                }
            }

            let mut tod_row = row![].spacing(6);
            for (lbl, tod, id_str) in [
                ("Midnight", 0.0f32, "fx-tod-midnight"),
                ("Dawn", 0.25, "fx-tod-dawn"),
                ("Noon", 0.50, "fx-tod-noon"),
                ("Dusk", 0.78, "fx-tod-dusk"),
            ] {
                let act = (self.fx_studio.fx_doc.time_of_day - tod).abs() < 0.08;
                let tb = tokens.clone();
                tod_row = tod_row.push(
                    container(
                        button(text(lbl).size(11))
                            .padding([5, 8])
                            .on_press(StudioOverlayMsg::FxSetTimeOfDay(tod))
                            .style(move |_, status| tb.button_tab_style(act, status)),
                    )
                    .id(Id::from(id_str)),
                );
            }

            let amb_on = self.fx_studio.fx_doc.ambient_enabled;
            let auto_on = self.fx_studio.fx_doc.day_night_auto;
            let left_col = column![
                text("Particles Preset").size(12),
                preset_row_1,
                preset_row_2,
                text("Time of Day Lighting").size(12),
                tod_row,
                row![
                    container(
                        button(
                            text(if amb_on {
                                "Ambient: ON"
                            } else {
                                "Ambient: OFF"
                            })
                            .size(11)
                        )
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::FxToggleAmbient)
                        .style(move |_, status| fx_amb.button_tab_style(amb_on, status)),
                    )
                    .id(Id::from("fx-toggle-ambient")),
                    container(
                        button(
                            text(if auto_on {
                                "Cycle: AUTO"
                            } else {
                                "Cycle: MANUAL"
                            })
                            .size(11)
                        )
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::FxToggleDayNightAuto)
                        .style(move |_, status| fx_auto.button_tab_style(auto_on, status)),
                    )
                    .id(Id::from("fx-toggle-auto")),
                ]
                .spacing(6),
                text(format!(
                    "Point Lights ({})",
                    self.fx_studio.fx_doc.lights.len()
                ))
                .size(12),
                row![
                    container(
                        button(text("+ Add Torch").size(11))
                            .padding([5, 9])
                            .on_press(StudioOverlayMsg::FxAddTorch)
                            .style(move |_, status| fx_add.button_secondary_style(status)),
                    )
                    .id(Id::from("fx-add-light")),
                    container(
                        button(text("Reset Lights").size(11))
                            .padding([5, 9])
                            .on_press(StudioOverlayMsg::FxClearExtraLights)
                            .style(move |_, status| fx_clr.button_secondary_style(status)),
                    )
                    .id(Id::from("fx-clear-lights")),
                    container(
                        button(text("Step FX").size(11))
                            .padding([5, 9])
                            .on_press(StudioOverlayMsg::FxStepPreview)
                            .style(move |_, status| fx_step.button_secondary_style(status)),
                    )
                    .id(Id::from("fx-step-preview")),
                ]
                .spacing(6),
            ]
            .spacing(8)
            .width(Length::Fixed(310.0));

            let preview_canvas = canvas::Canvas::new(FxPreviewCanvas {
                doc: self.fx_studio.fx_doc.clone(),
                emitter: self.fx_studio.emitter.clone(),
            })
            .width(Length::Fixed(370.0))
            .height(Length::Fixed(250.0));

            let modal_col = column![
                row![
                    text("FX & Lighting Studio").size(15),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Save & Apply").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::SaveFxStudio)
                            .style(move |_, status| fx_sv.button_primary_style(status)),
                    )
                    .id(Id::from("fx-save")),
                    container(
                        button(text("Close").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CloseFxStudio)
                            .style(move |_, status| fx_cls.button_secondary_style(status)),
                    )
                    .id(Id::from("close-fx-studio")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![left_col, preview_canvas].spacing(12),
                text(&self.fx_studio.status)
                    .size(11)
                    .color(tokens.muted_foreground),
            ]
            .spacing(8);

            container(
                container(modal_col)
                    .padding(16)
                    .width(Length::Fixed(730.0))
                    .style(move |_| fx_pop.surface_popover()),
            )
            .id(Id::from("fx-studio-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.gameplay3d_studio.modal_open {
            let gp_pop = tokens.clone();
            let gp_sv = tokens.clone();
            let gp_cls = tokens.clone();
            let atmo_btn =
                |preset: Atmosphere3dPreset, label: &'static str, id_name: &'static str| {
                    let active = self.gameplay3d_studio.doc.atmosphere == preset;
                    let tc = tokens.clone();
                    container(
                        button(text(label).size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::Gameplay3dSetAtmosphere(preset))
                            .style(move |_, status| tc.button_tab_style(active, status)),
                    )
                    .id(Id::from(id_name))
                };
            let t_add = tokens.clone();
            let t_rem = tokens.clone();
            let t_hp = tokens.clone();
            let t_spd = tokens.clone();
            let spd = self
                .gameplay3d_studio
                .doc
                .hazards
                .first()
                .map(|h| h.speed)
                .unwrap_or(0.0);
            let gp_col = column![
                row![
                    text("3D Gameplay & Atmosphere Studio").size(15),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Save & Apply").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::SaveGameplay3dStudio)
                            .style(move |_, status| gp_sv.button_primary_style(status)),
                    )
                    .id(Id::from("gp3d-save")),
                    container(
                        button(text("Close").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CloseGameplay3dStudio)
                            .style(move |_, status| gp_cls.button_secondary_style(status)),
                    )
                    .id(Id::from("close-gameplay3d-studio")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    text("Atmosphere:").size(12).color(tokens.muted_foreground),
                    atmo_btn(Atmosphere3dPreset::Day, "Day", "gp3d-atmo-day"),
                    atmo_btn(Atmosphere3dPreset::Dusk, "Dusk", "gp3d-atmo-dusk"),
                    atmo_btn(Atmosphere3dPreset::Night, "Night", "gp3d-atmo-night"),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![text(format!(
                    "Crystals: {}  |  Hazards: {} ({:.1} m/s)  |  Max HP: {}",
                    self.gameplay3d_studio.doc.collectibles.len(),
                    self.gameplay3d_studio.doc.hazards.len(),
                    spd,
                    self.gameplay3d_studio.doc.max_hp
                ))
                .size(12),],
                row![
                    container(
                        button(text("+ Crystal").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::Gameplay3dAddCrystal)
                            .style(move |_, status| t_add.button_secondary_style(status)),
                    )
                    .id(Id::from("gp3d-add-crystal")),
                    container(
                        button(text("- Crystal").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::Gameplay3dRemoveCrystal)
                            .style(move |_, status| t_rem.button_secondary_style(status)),
                    )
                    .id(Id::from("gp3d-remove-crystal")),
                    container(
                        button(text("Cycle Max HP").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::Gameplay3dCycleMaxHp)
                            .style(move |_, status| t_hp.button_secondary_style(status)),
                    )
                    .id(Id::from("gp3d-cycle-hp")),
                    container(
                        button(text("Hazard +Speed").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::Gameplay3dAdjustHazardSpeed(0.6))
                            .style(move |_, status| t_spd.button_secondary_style(status)),
                    )
                    .id(Id::from("gp3d-hazard-faster")),
                ]
                .spacing(6),
                text(&self.gameplay3d_studio.status)
                    .size(11)
                    .color(tokens.muted_foreground),
            ]
            .spacing(10);

            container(
                container(gp_col)
                    .padding(16)
                    .width(Length::Fixed(520.0))
                    .style(move |_| gp_pop.surface_popover()),
            )
            .id(Id::from("gameplay3d-studio-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.fx_studio.input_modal_open {
            let in_pop = tokens.clone();
            let in_sv = tokens.clone();
            let in_cls = tokens.clone();
            let in_apply = tokens.clone();
            let in_mute = tokens.clone();
            let in_tj = tokens.clone();
            let in_ti = tokens.clone();
            let in_th = tokens.clone();
            let in_ti_box = tokens.clone();

            let mut action_list = column![].spacing(4);
            for (action, bind_str) in binding_summary_list(&self.fx_studio.input_doc)
                .into_iter()
                .take(8)
            {
                let is_sel = self.fx_studio.selected_action == action;
                let tb = tokens.clone();
                let id_str = format!("input-action-{action}");
                action_list = action_list.push(
                    container(
                        button(
                            row![
                                text(action.clone()).size(11).width(Length::Fixed(120.0)),
                                text(bind_str).size(11),
                            ]
                            .spacing(8),
                        )
                        .padding([4, 8])
                        .width(Length::Fill)
                        .on_press(StudioOverlayMsg::InputSelectAction(action))
                        .style(move |_, status| tb.button_tab_style(is_sel, status)),
                    )
                    .id(Id::from(id_str)),
                );
            }

            let muted = self.fx_studio.audio_doc.master_muted;
            let right_col = column![
                text(format!(
                    "Selected Action: {}",
                    self.fx_studio.selected_action
                ))
                .size(12),
                row![
                    container(
                        text_input("e.g. Space, KeyJ, KeyF", &self.fx_studio.rebind_key_input)
                            .id(Id::from("input-rebind-text"))
                            .on_input(StudioOverlayMsg::InputRebindTextChanged)
                            .padding([5, 8])
                            .size(12)
                            .style(move |_, status| in_ti_box.text_input_style(status)),
                    )
                    .width(Length::Fixed(170.0)),
                    container(
                        button(text("Bind Key").size(11))
                            .padding([5, 10])
                            .on_press(StudioOverlayMsg::InputApplyRebind)
                            .style(move |_, status| in_apply.button_primary_style(status)),
                    )
                    .id(Id::from("input-apply-rebind")),
                ]
                .spacing(6),
                text("Audio Events & SFX").size(12),
                row![
                    container(
                        button(
                            text(if muted {
                                "Audio: MUTED"
                            } else {
                                "Audio: ACTIVE"
                            })
                            .size(11)
                        )
                        .padding([5, 9])
                        .on_press(StudioOverlayMsg::AudioToggleMute)
                        .style(move |_, status| in_mute.button_tab_style(!muted, status)),
                    )
                    .id(Id::from("audio-toggle-mute")),
                    container(
                        button(text("Test Jump").size(11))
                            .padding([5, 9])
                            .on_press(StudioOverlayMsg::AudioTestEvent("jump".to_string()))
                            .style(move |_, status| in_tj.button_secondary_style(status)),
                    )
                    .id(Id::from("audio-test-jump")),
                    container(
                        button(text("Test Interact").size(11))
                            .padding([5, 9])
                            .on_press(StudioOverlayMsg::AudioTestEvent("interact".to_string()))
                            .style(move |_, status| in_ti.button_secondary_style(status)),
                    )
                    .id(Id::from("audio-test-interact")),
                    container(
                        button(text("Test Hit").size(11))
                            .padding([5, 9])
                            .on_press(StudioOverlayMsg::AudioTestEvent("hit".to_string()))
                            .style(move |_, status| in_th.button_secondary_style(status)),
                    )
                    .id(Id::from("audio-test-hit")),
                ]
                .spacing(6),
            ]
            .spacing(8);

            let modal_col = column![
                row![
                    text("InputMap & Audio Studio").size(15),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Save & Apply").size(11))
                            .padding([4, 10])
                            .on_press(StudioOverlayMsg::SaveInputAudioStudio)
                            .style(move |_, status| in_sv.button_primary_style(status)),
                    )
                    .id(Id::from("input-save")),
                    container(
                        button(text("Close").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CloseInputMapStudio)
                            .style(move |_, status| in_cls.button_secondary_style(status)),
                    )
                    .id(Id::from("close-input-studio")),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                row![
                    container(action_list).width(Length::Fixed(310.0)),
                    right_col,
                ]
                .spacing(12),
                text(&self.fx_studio.status)
                    .size(11)
                    .color(tokens.muted_foreground),
            ]
            .spacing(8);

            container(
                container(modal_col)
                    .padding(16)
                    .width(Length::Fixed(700.0))
                    .style(move |_| in_pop.surface_popover()),
            )
            .id(Id::from("inputmap-modal"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.studios_menu_open {
            let tm_ts = tokens.clone();
            let tm_pt = tokens.clone();
            let tm_an = tokens.clone();
            let tm_cf = tokens.clone();
            let tm_wd = tokens.clone();
            let tm_rg = tokens.clone();
            let tm_fx = tokens.clone();
            let tm_in = tokens.clone();
            let tm_cl = tokens.clone();
            let tm_pop = tokens.clone();
            let menu_col = column![
                row![
                    text("Studios").size(15),
                    container(text("")).width(Length::Fill),
                    container(
                        button(text("Close").size(11))
                            .padding([4, 9])
                            .on_press(StudioOverlayMsg::CloseStudiosMenu)
                            .style(move |_, status| tm_cl.button_secondary_style(status)),
                    )
                    .id(Id::from("studios-menu-close")),
                ]
                .align_y(Alignment::Center),
                row![
                    container(
                        button(text("TileSet Studio").size(12))
                            .padding([7, 12])
                            .on_press(StudioOverlayMsg::OpenTileSetStudio)
                            .style(move |_, status| tm_ts.button_primary_style(status)),
                    )
                    .id(Id::from("open-tileset-studio")),
                    container(
                        button(
                            text(if self.tilemap.active_paint {
                                "Exit TileMap Paint"
                            } else {
                                "TileMap Paint"
                            })
                            .size(12)
                        )
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::ToggleTileMapPaint)
                        .style(move |_, status| tm_pt
                            .button_tab_style(self.tilemap.active_paint, status)),
                    )
                    .id(Id::from("toggle-tilemap-paint")),
                    container(
                        button(text("Sprite Anim").size(12))
                            .padding([7, 12])
                            .on_press(StudioOverlayMsg::OpenAnimStudio)
                            .style(move |_, status| tm_an.button_secondary_style(status)),
                    )
                    .id(Id::from("open-anim-studio")),
                ]
                .spacing(8),
                row![
                    container(
                        button(text("Character Foundry").size(12))
                            .padding([7, 12])
                            .on_press(StudioOverlayMsg::OpenCharFoundry)
                            .style(move |_, status| tm_cf.button_secondary_style(status)),
                    )
                    .id(Id::from("open-char-foundry")),
                    container(
                        button(text("Wardrobe & Gear").size(12))
                            .padding([7, 12])
                            .on_press(StudioOverlayMsg::OpenWardrobeStudio)
                            .style(move |_, status| tm_wd.button_secondary_style(status)),
                    )
                    .id(Id::from("open-wardrobe-studio")),
                    container(
                        button(text("Rig & IK Studio").size(12))
                            .padding([7, 12])
                            .on_press(StudioOverlayMsg::OpenRigStudio)
                            .style(move |_, status| tm_rg.button_secondary_style(status)),
                    )
                    .id(Id::from("open-rig-studio")),
                ]
                .spacing(8),
                row![
                    container(
                        button(text("FX & Lighting").size(12))
                            .padding([7, 12])
                            .on_press(StudioOverlayMsg::OpenFxStudio)
                            .style(move |_, status| tm_fx.button_secondary_style(status)),
                    )
                    .id(Id::from("open-fx-studio")),
                    container(
                        button(text("InputMap & Audio").size(12))
                            .padding([7, 12])
                            .on_press(StudioOverlayMsg::OpenInputMapStudio)
                            .style(move |_, status| tm_in.button_secondary_style(status)),
                    )
                    .id(Id::from("open-input-studio")),
                ]
                .spacing(8),
                row![container(
                    button(text("3D Gameplay & Sky").size(12))
                        .padding([7, 12])
                        .on_press(StudioOverlayMsg::OpenGameplay3dStudio)
                        .style({
                            let tm_g3 = tokens.clone();
                            move |_, status| tm_g3.button_secondary_style(status)
                        }),
                )
                .id(Id::from("open-gameplay3d-studio")),]
                .spacing(8),
            ]
            .spacing(10);

            container(
                container(menu_col)
                    .padding(16)
                    .width(Length::Fixed(520.0))
                    .style(move |_| tm_pop.surface_popover()),
            )
            .id(Id::from("studio-studios-menu"))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Center)
            .into()
        } else if self.tilemap.active_paint {
            let tool_btn = |t: TileTool, label: &'static str, id_name: &'static str| {
                let act = self.tilemap.tool == t;
                let tb = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::SetTileTool(t))
                        .style(move |_, status| tb.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let terr_btn = |tid: u8, layer: usize, label: &'static str, id_name: &'static str| {
                let act =
                    self.tilemap.selected_terrain == tid && self.tilemap.selected_layer == layer;
                let tb = tokens.clone();
                container(
                    button(text(label).size(11))
                        .padding([4, 8])
                        .on_press(StudioOverlayMsg::SelectTileTerrain(tid))
                        .style(move |_, status| tb.button_tab_style(act, status)),
                )
                .id(Id::from(id_name))
            };
            let tu = tokens.clone();
            let ts = tokens.clone();
            let td = tokens.clone();
            let tbar = tokens.clone();
            let bar = container(
                row![
                    tool_btn(TileTool::Brush, "Brush", "tilemap-tool-brush"),
                    tool_btn(TileTool::AutoTile, "AutoTile", "tilemap-tool-autotile"),
                    tool_btn(TileTool::Erase, "Erase", "tilemap-tool-erase"),
                    tool_btn(TileTool::Eyedrop, "Pick", "tilemap-tool-eyedrop"),
                    terr_btn(1, 0, "Ground", "tilemap-terrain-ground"),
                    terr_btn(2, 1, "Wall", "tilemap-terrain-wall"),
                    container(
                        button(text("Undo").size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::TileMapUndo)
                            .style(move |_, status| tu.button_secondary_style(status)),
                    )
                    .id(Id::from("tilemap-undo-btn")),
                    container(
                        button(text("Save").size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::SaveTileMap)
                            .style(move |_, status| ts.button_primary_style(status)),
                    )
                    .id(Id::from("tilemap-save-btn")),
                    container(
                        button(text("Done").size(11))
                            .padding([4, 8])
                            .on_press(StudioOverlayMsg::CloseTileMapPaint)
                            .style(move |_, status| td.button_secondary_style(status)),
                    )
                    .id(Id::from("tilemap-paint-close")),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .id(Id::from("tilemap-brush-bar"))
            .padding([6, 10])
            .style(move |_| tbar.surface_toolbar());

            container(bar)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Top)
                .into()
        } else {
            container(text("")).width(Length::Fill).into()
        };

        let ta_in = tokens.clone();
        let ta_ask = tokens.clone();
        let mut ai_row = row![].spacing(6).align_y(Alignment::Center);
        if self.mode == InteractionMode::Edit || self.has_selection {
            ai_row = ai_row
                .push(scope_btn(
                    ScopeTier::SingleInstance,
                    "Single",
                    "ai-scope-single",
                ))
                .push(scope_btn(
                    ScopeTier::Collection,
                    "Collection",
                    "ai-scope-collection",
                ))
                .push(scope_btn(ScopeTier::GeneratorRule, "Rule", "ai-scope-rule"));
        }
        ai_row = ai_row
            .push(
                container(
                    text_input(
                        "Ask AI to refine this app/game...",
                        &self.authoring.ai_prompt,
                    )
                    .on_input(StudioOverlayMsg::AiPromptChanged)
                    .style(move |_, status| ta_in.text_input_style(status))
                    .size(13),
                )
                .id(Id::from("ai-prompt-input"))
                .width(Length::Fill),
            )
            .push(
                container(
                    button(text("Ask AI").size(13))
                        .on_press(StudioOverlayMsg::AskAi)
                        .style(move |_, status| ta_ask.button_primary_style(status)),
                )
                .id(Id::from("ai-ask-btn")),
            );
        if self.authoring.ai_in_flight {
            let ta_can = tokens.clone();
            ai_row = ai_row.push(
                container(
                    button(text("Cancel").size(13))
                        .on_press(StudioOverlayMsg::CancelAi)
                        .style(move |_, status| ta_can.button_secondary_style(status)),
                )
                .id(Id::from("ai-cancel-btn")),
            );
        }
        let mut ai_col = column![ai_row].spacing(6);

        if let Some(prop) = &self.authoring.pending_proposal {
            ai_col = ai_col.push(
                text(format!(
                    "Proposal [{}]: {} (Files: {})",
                    prop.job_id,
                    prop.explanation,
                    prop.affected_files.join(", ")
                ))
                .size(12),
            );
            for diff in prop.diffs.iter().take(2) {
                for line in diff.lines.iter().take(4) {
                    ai_col = ai_col.push(
                        text(format!("  {} {} {}", diff.rel_path, line.prefix, line.text))
                            .size(11)
                            .color(tokens.muted_foreground),
                    );
                }
            }
            let ta_acc = tokens.clone();
            let ta_rej = tokens.clone();
            ai_col = ai_col.push(
                row![
                    container(
                        button(text("Accept AI").size(12))
                            .on_press(StudioOverlayMsg::AcceptAiProposal)
                            .style(move |_, status| ta_acc.button_primary_style(status)),
                    )
                    .id(Id::from("ai-accept-btn")),
                    container(
                        button(text("Reject AI").size(12))
                            .on_press(StudioOverlayMsg::RejectAiProposal)
                            .style(move |_, status| ta_rej.button_destructive_style(status)),
                    )
                    .id(Id::from("ai-reject-btn")),
                ]
                .spacing(8),
            );
        }

        if self.authoring.ai_in_flight {
            ai_col = ai_col.push(
                text(format!(
                    "AI [{} · {} chars] {}",
                    self.authoring.ai_stage,
                    self.authoring.ai_stream_chars,
                    self.authoring.ai_stream_preview
                ))
                .size(11)
                .color(tokens.info),
            );
        }

        if !self.authoring.ai_status.is_empty() {
            ai_col = ai_col.push(text(&self.authoring.ai_status).size(11).color(
                if self.authoring.ai_status.contains("failed") {
                    tokens.error
                } else {
                    tokens.muted_foreground
                },
            ));
        }

        let t_ai = tokens.clone();
        let ai_bar = container(ai_col)
            .id(Id::from("studio-ai-bar"))
            .padding(8)
            .width(Length::Fill)
            .style(move |_| t_ai.surface_toolbar());

        let left_drawer: Option<SurfaceElement<'_, Self::Message>> = if self.workbench.open {
            let tab_btn = |tab: WorkbenchTab, label: &str, id_str: &'static str| {
                let active = self.workbench.tab == tab;
                let title = if active {
                    format!("{label} *")
                } else {
                    label.to_string()
                };
                let tw = tokens.clone();
                container(
                    button(text(title).size(11))
                        .on_press(StudioOverlayMsg::SelectWorkbenchTab(tab))
                        .style(move |_, status| tw.button_tab_style(active, status)),
                )
                .id(Id::from(id_str))
            };
            let diag_title = if self.workbench.diagnostics.is_empty() {
                "Diag".to_string()
            } else {
                format!("Diag({})", self.workbench.diagnostics.len())
            };
            let mut wb_col = column![row![
                tab_btn(WorkbenchTab::Files, "Files", "workbench-tab-files"),
                tab_btn(WorkbenchTab::Hierarchy, "Tree", "workbench-tab-hierarchy"),
                tab_btn(
                    WorkbenchTab::Diagnostics,
                    &diag_title,
                    "workbench-tab-diagnostics"
                ),
                tab_btn(WorkbenchTab::Assets, "Assets", "workbench-tab-assets"),
                tab_btn(WorkbenchTab::Memory, "Mem", "workbench-tab-memory"),
            ]
            .spacing(4),]
            .spacing(6);

            match self.workbench.tab {
                WorkbenchTab::Files => {
                    wb_col = wb_col.push(text("Project Sources").size(12));
                    for (idx, file) in self.workbench.files.iter().take(8).enumerate() {
                        let is_sel = idx == self.workbench.selected_file_idx;
                        let prefix = if is_sel { "> " } else { "  " };
                        let tf = tokens.clone();
                        wb_col = wb_col.push(
                            container(
                                button(text(format!("{prefix}{}", file.rel_path)).size(11))
                                    .on_press(StudioOverlayMsg::SelectWorkbenchFile(idx))
                                    .style(move |_, status| tf.button_tab_style(is_sel, status)),
                            )
                            .id(Id::from(format!("workbench-file-{idx}"))),
                        );
                    }
                    if let Some(sel) = self.workbench.files.get(self.workbench.selected_file_idx) {
                        wb_col = wb_col.push(
                            text(format!(
                                "Symbols: {}",
                                if sel.symbols.is_empty() {
                                    "(none)".to_string()
                                } else {
                                    sel.symbols.join(", ")
                                }
                            ))
                            .size(11)
                            .color(tokens.muted_foreground),
                        );
                    }
                    let editing_label = self
                        .workbench
                        .editor_rel_path
                        .as_deref()
                        .unwrap_or("(no file)");
                    let dirty_mark = if self.workbench.editor_dirty {
                        " *"
                    } else {
                        ""
                    };
                    let focus_note = self
                        .workbench
                        .editor_focus_line
                        .map(|ln| format!(" @line {ln}"))
                        .unwrap_or_default();
                    let line_count = self.workbench.editor_buffer.lines().count().max(1);
                    let mut gutter_col = column![].spacing(0).width(Length::Fixed(34.0));
                    for ln in 1..=line_count.min(400) {
                        let is_diag = self.workbench.diagnostics.iter().any(|d| {
                            Some(d.rel_path.as_str()) == self.workbench.editor_rel_path.as_deref()
                                && d.line == ln
                        });
                        let is_focus = self.workbench.editor_focus_line == Some(ln);
                        let marker = if is_diag {
                            "!"
                        } else if is_focus {
                            ">"
                        } else {
                            " "
                        };
                        let col_rgb = if is_diag {
                            tokens.error
                        } else if is_focus {
                            tokens.warning
                        } else {
                            tokens.muted_foreground
                        };
                        gutter_col = gutter_col
                            .push(text(format!("{marker}{ln:>3}")).size(11).color(col_rgb));
                    }
                    let t_ed = tokens.clone();
                    let t_cf = tokens.clone();
                    let t_sv = tokens.clone();
                    let t_rv = tokens.clone();
                    let t_rm = tokens.clone();
                    let t_ro = tokens.clone();
                    let t_rn = tokens.clone();
                    let t_rp = tokens.clone();
                    let t_ra = tokens.clone();
                    wb_col = wb_col
                        .push(
                            text(format!(
                                "Source Editor: {editing_label}{dirty_mark}{focus_note}"
                            ))
                            .size(12),
                        )
                        .push(
                            container(
                                row![
                                    container(scrollable(gutter_col).height(Length::Fixed(180.0)))
                                        .id(Id::from("source-line-gutter"))
                                        .padding([4, 2]),
                                    container(
                                        text_editor(&self.source_editor.0)
                                            .highlight_with::<AtSyntaxHighlighter>(
                                                (),
                                                at_highlight_format
                                            )
                                            .on_action(StudioOverlayMsg::SourceEditorAction)
                                            .style(move |_, status| t_ed.text_editor_style(status))
                                            .height(Length::Fixed(180.0)),
                                    )
                                    .id(Id::from("source-editor-input"))
                                    .width(Length::Fill),
                                ]
                                .spacing(4),
                            )
                            .padding(2)
                            .style(move |_| t_cf.surface_code_frame()),
                        )
                        .push(
                            row![
                                    container(
                                        button(text("Save Source").size(11))
                                            .on_press(StudioOverlayMsg::SourceEditorSave)
                                            .style(
                                                move |_, status| t_sv.button_primary_style(status)
                                            ),
                                    )
                                    .id(Id::from("source-save-btn")),
                                    container(
                                        button(text("Revert").size(11))
                                            .on_press(StudioOverlayMsg::SourceEditorRevert)
                                            .style(move |_, status| t_rv
                                                .button_secondary_style(status)),
                                    )
                                    .id(Id::from("source-revert-btn")),
                                ]
                            .spacing(6),
                        );
                    if !self.workbench.editor_status.is_empty() {
                        wb_col = wb_col.push(
                            text(&self.workbench.editor_status)
                                .size(11)
                                .color(tokens.success),
                        );
                    }
                    if let Some(err) = &self.workbench.editor_error {
                        wb_col = wb_col.push(
                            text(format!("Editor Error: {err}"))
                                .size(11)
                                .color(tokens.error),
                        );
                        if !self.workbench.diagnostics.is_empty() {
                            let t_fix = tokens.clone();
                            wb_col = wb_col.push(
                                container(
                                    button(text("Ask AI to Fix").size(11))
                                        .on_press(StudioOverlayMsg::AskAiFixDiagnostics)
                                        .style(move |_, status| t_fix.button_primary_style(status)),
                                )
                                .id(Id::from("diag-ai-fix-files-btn")),
                            );
                        }
                    }
                    wb_col = wb_col
                        .push(text("Cross-File Rename").size(12))
                        .push(
                            container(
                                text_input("Module (e.g. target)", &self.workbench.rename_module)
                                    .on_input(StudioOverlayMsg::RenameModuleChanged)
                                    .style(move |_, status| t_rm.text_input_style(status))
                                    .size(11),
                            )
                            .id(Id::from("rename-module-input")),
                        )
                        .push(
                            container(
                                text_input("Old symbol", &self.workbench.rename_old)
                                    .on_input(StudioOverlayMsg::RenameOldChanged)
                                    .style(move |_, status| t_ro.text_input_style(status))
                                    .size(11),
                            )
                            .id(Id::from("rename-old-input")),
                        )
                        .push(
                            container(
                                text_input("New symbol", &self.workbench.rename_new)
                                    .on_input(StudioOverlayMsg::RenameNewChanged)
                                    .style(move |_, status| t_rn.text_input_style(status))
                                    .size(11),
                            )
                            .id(Id::from("rename-new-input")),
                        )
                        .push(
                            row![
                                    container(
                                        button(text("Preview").size(11))
                                            .on_press(StudioOverlayMsg::PreviewCrossFileRename)
                                            .style(move |_, status| t_rp
                                                .button_secondary_style(status)),
                                    )
                                    .id(Id::from("rename-preview-btn")),
                                    container(
                                        button(text("Apply").size(11))
                                            .on_press(StudioOverlayMsg::ApplyCrossFileRename)
                                            .style(
                                                move |_, status| t_ra.button_primary_style(status)
                                            ),
                                    )
                                    .id(Id::from("rename-apply-btn")),
                                ]
                            .spacing(6),
                        );
                    if let Some(prev) = &self.workbench.rename_preview {
                        wb_col = wb_col.push(
                            text(format!(
                                "Affected ({} refs): {}",
                                prev.reference_count,
                                prev.affected_files.join(", ")
                            ))
                            .size(11)
                            .color(tokens.info),
                        );
                    }
                    if !self.workbench.refactor_status.is_empty() {
                        wb_col = wb_col.push(
                            text(&self.workbench.refactor_status)
                                .size(11)
                                .color(tokens.success),
                        );
                    }
                    if let Some(err) = &self.workbench.refactor_error {
                        wb_col =
                            wb_col.push(text(format!("Error: {err}")).size(11).color(tokens.error));
                    }
                }
                WorkbenchTab::Hierarchy => {
                    wb_col = wb_col.push(text("Scene Hierarchy").size(12));
                    if self.workbench.hierarchy_nodes.is_empty() {
                        wb_col = wb_col.push(
                            text("(no scene nodes discovered)")
                                .size(11)
                                .color(tokens.muted_foreground),
                        );
                    } else {
                        for (idx, node) in self.workbench.hierarchy_nodes.iter().enumerate() {
                            let is_sel = self.workbench.selected_hierarchy_idx == Some(idx);
                            let prefix = if is_sel { "* " } else { "  " };
                            let th = tokens.clone();
                            wb_col = wb_col.push(
                                container(
                                    button(text(format!("{prefix}{}", node.label)).size(11))
                                        .on_press(StudioOverlayMsg::SelectHierarchyNode(idx))
                                        .style(move |_, status| {
                                            th.button_tab_style(is_sel, status)
                                        }),
                                )
                                .id(Id::from(format!("hierarchy-node-{idx}"))),
                            );
                        }
                    }
                }
                WorkbenchTab::Diagnostics => {
                    wb_col = wb_col.push(text("Diagnostics & Compiler Output").size(12));
                    if self.workbench.diagnostics.is_empty() {
                        wb_col = wb_col.push(
                            text("No diagnostics. Build clean.")
                                .size(11)
                                .color(tokens.success),
                        );
                    } else {
                        let t_fix2 = tokens.clone();
                        wb_col = wb_col.push(
                            container(
                                button(text("Ask AI to Fix Diagnostics").size(11))
                                    .on_press(StudioOverlayMsg::AskAiFixDiagnostics)
                                    .style(move |_, status| t_fix2.button_primary_style(status)),
                            )
                            .id(Id::from("diag-ai-fix-btn")),
                        );
                        for (idx, d) in self.workbench.diagnostics.iter().enumerate() {
                            let td = tokens.clone();
                            wb_col = wb_col.push(
                                container(
                                    button(
                                        text(format!(
                                            "{}:{}:{} [{}] {}",
                                            d.rel_path, d.line, d.col, d.code, d.message
                                        ))
                                        .size(11),
                                    )
                                    .on_press(StudioOverlayMsg::JumpToDiagnostic(idx))
                                    .style(move |_, status| td.button_secondary_style(status)),
                                )
                                .id(Id::from(format!("diag-item-{idx}"))),
                            );
                        }
                    }
                }
                WorkbenchTab::Assets => {
                    wb_col = wb_col.push(text("Managed Assets").size(12));
                    for (idx, asset) in self.workbench.assets.iter().take(6).enumerate() {
                        let gen_txt = asset
                            .live_generation
                            .map(|g| format!(" gen={g}"))
                            .unwrap_or_default();
                        let label_row = row![text(format!(
                            "{} ({}B, {}){}",
                            asset.rel_path, asset.byte_len, asset.sha256_prefix, gen_txt
                        ))
                        .size(11)]
                        .spacing(4)
                        .align_y(Alignment::Center);
                        let lower = asset.rel_path.to_ascii_lowercase();
                        let row_with_play = if lower.ends_with(".wav") || lower.ends_with(".ogg") {
                            let tp = tokens.clone();
                            label_row.push(
                                container(
                                    button(text("Play Sound").size(10))
                                        .on_press(StudioOverlayMsg::AuditionAsset(idx))
                                        .style(move |_, status| tp.button_secondary_style(status)),
                                )
                                .id(Id::from(format!("asset-play-{idx}"))),
                            )
                        } else if self.is_view3d
                            && (lower.ends_with(".glb") || lower.ends_with(".gltf"))
                        {
                            let t3 = tokens.clone();
                            label_row.push(
                                container(
                                    button(text("Insert 3D").size(10))
                                        .on_press(StudioOverlayMsg::InsertGlbAsset(idx))
                                        .style(move |_, status| t3.button_primary_style(status)),
                                )
                                .id(Id::from(format!("asset-insert-3d-{idx}"))),
                            )
                        } else {
                            label_row
                        };
                        wb_col = wb_col.push(row_with_play);
                    }
                    let kind_pill =
                        |kind: AssetKind, label: &'static str, id_name: &'static str| {
                            let act = self.workbench.asset_kind == kind;
                            let tk = tokens.clone();
                            container(
                                button(text(label).size(11))
                                    .on_press(StudioOverlayMsg::AssetKindChanged(kind))
                                    .style(move |_, status| tk.button_tab_style(act, status)),
                            )
                            .id(Id::from(id_name))
                        };
                    let t_as = tokens.clone();
                    let t_ab = tokens.clone();
                    let t_ar = tokens.clone();
                    let t_al = tokens.clone();
                    let t_ai = tokens.clone();
                    let t_au = tokens.clone();
                    wb_col = wb_col
                        .push(text("Import Asset").size(12))
                        .push(
                            row![
                                    container(
                                        text_input(
                                            "Source path",
                                            &self.workbench.asset_source_path
                                        )
                                        .on_input(StudioOverlayMsg::AssetSourceChanged)
                                        .style(move |_, status| t_as.text_input_style(status))
                                        .size(11),
                                    )
                                    .id(Id::from("asset-source-input"))
                                    .width(Length::Fill),
                                    container(
                                        button(text("Browse...").size(10))
                                            .on_press(StudioOverlayMsg::BrowseAssetFile)
                                            .style(move |_, status| t_ab
                                                .button_secondary_style(status)),
                                    )
                                    .id(Id::from("asset-browse-btn")),
                                ]
                            .spacing(4)
                            .align_y(Alignment::Center),
                        )
                        .push(
                            row![
                                kind_pill(AssetKind::Png, "PNG", "asset-kind-png"),
                                kind_pill(AssetKind::MeshJson, "Mesh", "asset-kind-mesh"),
                                kind_pill(AssetKind::Glb, "GLB", "asset-kind-glb"),
                                kind_pill(AssetKind::Ogg, "OGG", "asset-kind-ogg"),
                                kind_pill(AssetKind::Wav, "WAV", "asset-kind-wav"),
                            ]
                            .spacing(4),
                        )
                        .push(
                            container(
                                text_input("assets/...", &self.workbench.asset_rel_path)
                                    .on_input(StudioOverlayMsg::AssetRelPathChanged)
                                    .style(move |_, status| t_ar.text_input_style(status))
                                    .size(11),
                            )
                            .id(Id::from("asset-relpath-input")),
                        )
                        .push(
                            container(
                                text_input("License", &self.workbench.asset_license)
                                    .on_input(StudioOverlayMsg::AssetLicenseChanged)
                                    .style(move |_, status| t_al.text_input_style(status))
                                    .size(11),
                            )
                            .id(Id::from("asset-license-input")),
                        )
                        .push(
                            row![
                                    container(
                                        button(text("Import").size(11))
                                            .on_press(StudioOverlayMsg::ImportAsset)
                                            .style(
                                                move |_, status| t_ai.button_primary_style(status)
                                            ),
                                    )
                                    .id(Id::from("asset-import-btn")),
                                    container(
                                        button(text("Undo Asset").size(11))
                                            .on_press(StudioOverlayMsg::UndoLastAsset)
                                            .style(move |_, status| t_au
                                                .button_secondary_style(status)),
                                    )
                                    .id(Id::from("asset-undo-btn")),
                                ]
                            .spacing(6),
                        );
                    if !self.workbench.asset_status.is_empty() {
                        wb_col = wb_col.push(
                            text(&self.workbench.asset_status)
                                .size(11)
                                .color(tokens.success),
                        );
                    }
                    if let Some(err) = &self.workbench.asset_error {
                        wb_col =
                            wb_col.push(text(format!("Error: {err}")).size(11).color(tokens.error));
                    }
                }
                WorkbenchTab::Memory => {
                    let t_mn = tokens.clone();
                    let t_ma = tokens.clone();
                    wb_col = wb_col
                        .push(text("Project Memory (.forge/memory.json)").size(12))
                        .push(
                            row![
                                container(
                                    text_input(
                                        "Add confirmed preference...",
                                        &self.workbench.memory_new_draft
                                    )
                                    .on_input(StudioOverlayMsg::MemoryNewDraftChanged)
                                    .style(move |_, status| t_mn.text_input_style(status))
                                    .size(11),
                                )
                                .id(Id::from("memory-new-input"))
                                .width(Length::Fill),
                                container(
                                    button(text("Add").size(11))
                                        .on_press(StudioOverlayMsg::AddMemoryEntry)
                                        .style(move |_, status| t_ma.button_primary_style(status)),
                                )
                                .id(Id::from("memory-add-btn")),
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center),
                        );
                    if self.workbench.memory_entries.is_empty() {
                        wb_col = wb_col.push(
                            text("(no confirmed preferences yet)")
                                .size(11)
                                .color(tokens.muted_foreground),
                        );
                    } else {
                        for (idx, item) in self.workbench.memory_entries.iter().enumerate() {
                            let t_mi = tokens.clone();
                            let t_ms = tokens.clone();
                            let t_md = tokens.clone();
                            wb_col = wb_col
                                .push(
                                    text(format!("{} (r{})", item.id, item.confirmed_at_seq))
                                        .size(10)
                                        .color(tokens.muted_foreground),
                                )
                                .push(
                                    container(
                                        text_input("Preference", &item.draft)
                                            .on_input(move |v| {
                                                StudioOverlayMsg::MemoryEntryDraftChanged(idx, v)
                                            })
                                            .style(move |_, status| t_mi.text_input_style(status))
                                            .size(11),
                                    )
                                    .id(Id::from(format!("memory-edit-input-{idx}"))),
                                )
                                .push(
                                    row![
                                        container(
                                            button(text("Save").size(10))
                                                .on_press(StudioOverlayMsg::SaveMemoryEntry(idx))
                                                .style(move |_, status| t_ms
                                                    .button_primary_style(status)),
                                        )
                                        .id(Id::from(format!("memory-save-{idx}"))),
                                        container(
                                            button(text("Delete").size(10))
                                                .on_press(StudioOverlayMsg::DeleteMemoryEntry(idx))
                                                .style(move |_, status| t_md
                                                    .button_destructive_style(status)),
                                        )
                                        .id(Id::from(format!("memory-delete-{idx}"))),
                                    ]
                                    .spacing(4),
                                );
                        }
                    }
                    if !self.workbench.memory_status.is_empty() {
                        wb_col = wb_col.push(
                            text(&self.workbench.memory_status)
                                .size(11)
                                .color(tokens.success),
                        );
                    }
                    if let Some(err) = &self.workbench.memory_error {
                        wb_col =
                            wb_col.push(text(format!("Error: {err}")).size(11).color(tokens.error));
                    }
                }
            }

            let t_wb = tokens.clone();
            Some(
                container(scrollable(wb_col))
                    .id(Id::from("studio-workbench"))
                    .padding(10)
                    .width(Length::Fixed(280.0))
                    .style(move |_| t_wb.surface_panel())
                    .into(),
            )
        } else {
            None
        };

        let mid_row = match (left_drawer, drawer) {
            (Some(wb), Some(insp)) => row![wb, workspace_left, insp]
                .spacing(10)
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill),
            (Some(wb), None) => row![wb, workspace_left]
                .spacing(10)
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill),
            (None, Some(insp)) => row![workspace_left, insp]
                .spacing(10)
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill),
            (None, None) => row![workspace_left]
                .padding(10)
                .width(Length::Fill)
                .height(Length::Fill),
        };

        let root: SurfaceElement<'_, Self::Message> = column![top_bar, mid_row, ai_bar,]
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        themer(Some(tokens.iced_theme()), root).into()
    }

    fn update(&mut self, message: Self::Message) {
        match message {
            StudioOverlayMsg::InspectorDraftChanged(idx, val) => {
                if let Some(f) = self.authoring.fields.get_mut(idx) {
                    f.draft = val;
                }
            }
            StudioOverlayMsg::AiPromptChanged(val) => {
                self.authoring.ai_prompt = val;
            }
            StudioOverlayMsg::SourceEditorChanged(val) => {
                self.workbench.set_editor_buffer(val.clone());
                self.source_editor.0 = text_editor::Content::with_text(&val);
            }
            StudioOverlayMsg::SourceEditorAction(action) => {
                let is_edit = action.is_edit();
                self.source_editor.0.perform(action);
                if is_edit {
                    self.workbench
                        .set_editor_buffer(self.source_editor.0.text());
                }
            }
            StudioOverlayMsg::MemoryNewDraftChanged(val) => {
                self.workbench.memory_new_draft = val;
            }
            StudioOverlayMsg::MemoryEntryDraftChanged(idx, val) => {
                if let Some(m) = self.workbench.memory_entries.get_mut(idx) {
                    m.draft = val;
                }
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
            StudioOverlayMsg::AssetSourceChanged(val) => {
                self.workbench.asset_source_path = val;
            }
            StudioOverlayMsg::AssetRelPathChanged(val) => {
                self.workbench.asset_rel_path = val;
            }
            StudioOverlayMsg::AssetLicenseChanged(val) => {
                self.workbench.asset_license = val;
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
            other => {
                self.pending_msg = Some(other.clone());
                self.pending_msgs.push(other);
            }
        }
    }

    fn background(&self) -> Color {
        Color::TRANSPARENT
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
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
    pub product_keys_received: Vec<String>,
    pub authoring: AuthoringUiState,
    pending_scope_revision: Option<forge_project::ProjectRevision>,
    pub workbench: WorkbenchUiState,
    pub export_modal: ExportModalState,
    pub tilemap: TileMapEditorState,
    pub anim_studio: SpriteAnimStudioState,
    pub char_studio: CharacterStudioState,
    pub rig_studio: RigStudioState,
    pub fx_studio: FxInputStudioState,
    pub gameplay3d_studio: Gameplay3dStudioState,
    pub app_data: AppDataStore,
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
                session.viewport = fit_2d_viewport(&obs.scene_shapes, width, height);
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

        let topdown = if session.live.profile == ProjectProfileKind::Scene2D {
            TopdownAvSession::start(&session.project.source_files, &session.project.asset_files)
                .ok()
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
        let app_data = AppDataStore::load_or_default(&project_root.join(DEFAULT_APP_DATA_REL));
        let gameplay_doc = (session.live.profile == ProjectProfileKind::Scene2D)
            .then(|| load_gameplay2d_doc(project_root))
            .flatten();
        let input_state = InputState2D::new(fx_studio.input_doc.clone());
        let mut rt = Self {
            session,
            topdown,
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
            product_keys_received: Vec::new(),
            authoring: AuthoringUiState::default(),
            pending_scope_revision: None,
            workbench: WorkbenchUiState::default(),
            export_modal: ExportModalState::default(),
            tilemap,
            anim_studio,
            char_studio,
            rig_studio,
            fx_studio,
            gameplay3d_studio,
            app_data,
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

    pub fn handle_play_key(&mut self, key: &str) {
        if key.eq_ignore_ascii_case("r") && self.play_gameplay.is_some() {
            if let Some(gp) = self.play_gameplay.as_mut() {
                gp.reset();
                self.play_hud_summary = Some(gp.hud_summary());
            }
            self.ensure_play_2d_world();
            self.product_events_dispatched += 1;
            self.sync_surfaces();
            return;
        }
        if key.eq_ignore_ascii_case("r") {
            if let Some(w) = self.play_3d_world.as_mut() {
                if let Some(gp) = self.play_gameplay_3d.as_mut() {
                    gp.reset();
                    w.set_spawn(gp.doc.spawn_pos);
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
                self.product_events_dispatched += 1;
                self.sync_surfaces();
                return;
            }
        }
        if let Some(td) = self.topdown.as_mut() {
            let (ix, iy) = match key.to_ascii_lowercase().as_str() {
                "w" | "arrowup" => (0.0_f32, 1.0_f32),
                "s" | "arrowdown" => (0.0, -1.0),
                "a" | "arrowleft" => (-1.0, 0.0),
                "d" | "arrowright" => (1.0, 0.0),
                _ => (0.0, 0.0),
            };
            if ix != 0.0 || iy != 0.0 {
                let _ = td.tick(0, ix, iy, 0.25);
            }
        } else {
            let _ = dispatch_play_key(
                &mut self.session,
                key,
                self.product_ui.primary_event.as_deref(),
            );
        }
        self.product_events_dispatched += 1;
    }

    pub fn tick_app_timers(&mut self, dt: f32) -> Vec<String> {
        let finished = self.app_data.tick_timers(dt);
        if self.app_data.has_running_timers() || !finished.is_empty() {
            let path = self.session.project.roots.root.join(DEFAULT_APP_DATA_REL);
            let _ = self.app_data.save(&path);
            if !finished.is_empty() {
                self.trigger_audio_event("victory");
            }
            self.sync_surfaces();
        }
        finished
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
        let key = node.source_key.or_else(|| {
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
        let sel = forge_runtime::Selection {
            project_id: self.session.project.revision.project_id.clone(),
            revision_seq: self.session.project.revision.seq,
            session_id: self.session.live.session_id,
            frame_seq: self.session.live.frame_seq,
            instance_path: vec![node.instance_name.clone()],
            source_key: key.clone(),
            is_readonly: false,
            readonly_reason: None,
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
                self.session.viewport = fit_2d_viewport(&obs.scene_shapes, self.width, self.height);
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

    pub(crate) fn select_first_editable_fallback(&mut self) -> Option<String> {
        let first_editable = self
            .session
            .project
            .source_index
            .entries
            .iter()
            .find(|e| {
                matches!(
                    e.kind,
                    SourceEntryKind::ModelField { .. } | SourceEntryKind::ViewElement { .. }
                )
            })
            .map(|e| e.key.clone())?;
        let decl = if first_editable.decl.is_empty() {
            "App".to_string()
        } else {
            first_editable.decl.clone()
        };
        let sel = forge_runtime::Selection {
            project_id: self.session.project.revision.project_id.clone(),
            revision_seq: self.session.project.revision.seq,
            session_id: self.session.live.session_id,
            frame_seq: 0,
            instance_path: vec![decl],
            source_key: Some(first_editable),
            is_readonly: false,
            readonly_reason: None,
        };
        self.session.inspector = Some(self.session.build_inspector(&sel));
        self.session.selection = Some(sel);
        self.last_selected_key = self
            .session
            .selection
            .as_ref()
            .and_then(|s| s.source_key.clone());
        self.selected_instance_name().map(str::to_string)
    }

    pub fn dismiss_active_modals(&mut self) {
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
                    w.set_spawn(gp.doc.spawn_pos);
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

        let gameplay_active = self
            .play_gameplay_3d
            .as_ref()
            .map(|g| g.outcome == Gameplay3dOutcome::Playing)
            .unwrap_or(true);

        let mut jumped = false;
        let mut hit_cue = false;
        let mut pickup_cue = false;
        let mut victory_cue = false;
        if let Some(w) = self.play_3d_world.as_mut() {
            let (pos_now, vel_now, grounded_now, yaw_now) = if gameplay_active {
                let res = w.step_fixed(dt, [mv[0], -mv[1]], jump);
                jumped = res.jumped_just_now;
                hit_cue = res.hit_wall_just_now || res.respawned_just_now;
                if res.respawned_just_now {
                    if let Some(gp) = self.play_gameplay_3d.as_ref() {
                        w.set_spawn(gp.active_checkpoint);
                    }
                }
                (res.pos, res.velocity, res.grounded, res.facing_yaw)
            } else {
                (w.pos, [0.0, 0.0, 0.0], w.grounded, w.facing_yaw)
            };

            if let Some(gp) = self.play_gameplay_3d.as_mut() {
                let ev = gp.step(dt, pos_now);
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

        let _ = self.session.click_at(logical_pt, false);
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
        if self.session.live.profile == ProjectProfileKind::Scene2D {
            self.topdown = TopdownAvSession::start(
                &self.session.project.source_files,
                &self.session.project.asset_files,
            )
            .ok();
        }
        self.workbench.editor_dirty = false;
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
        self.workbench.editor_dirty = false;
        self.restore_selection_after_edit();
        self.sync_surfaces();
        Ok(target_pos)
    }

    /// True whenever Studio creation controls should be composited over the product.
    pub fn overlay_drawn(&self) -> bool {
        self.session.dispatcher.mode != InteractionMode::Play
    }

    pub fn sync_surfaces(&mut self) {
        self.product_ui.interaction_count = self.product_events_dispatched;
        self.product_ui.hud_visible = self.session.dispatcher.mode != InteractionMode::Play;
        self.product_ui.workbench_open = self.workbench.open;
        self.product_ui.sync_from_session(&mut self.session);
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
        } else if let Some(td) = &self.topdown {
            let [sx, sy] = td.player_pos();
            let actor_idx = self
                .product_ui
                .scene_shapes
                .iter()
                .position(|s| s.instance_name == "scout")
                .or_else(|| (self.product_ui.scene_shapes.len() > 1).then_some(1));
            if let Some(actor) = actor_idx.and_then(|i| self.product_ui.scene_shapes.get_mut(i)) {
                actor.x = sx;
                actor.y = sy;
            }
        }
        self.product_ui.tilemap = Some(self.tilemap.tilemap.clone());
        self.product_ui.tileset = Some(self.tilemap.tileset.clone());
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
        self.product_ui.play_hud_line = self.play_hud_summary.clone();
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
        self.overlay_ui.tilemap = self.tilemap.clone();
        self.overlay_ui.anim_studio = self.anim_studio.clone();
        self.overlay_ui.char_studio = self.char_studio.clone();
        self.overlay_ui.rig_studio = self.rig_studio.clone();
        self.overlay_ui.fx_studio = self.fx_studio.clone();
        self.overlay_ui.gameplay3d_studio = self.gameplay3d_studio.clone();
        self.overlay_ui.sync_from_session(&self.session);
        self.authoring
            .sync_from_session(&self.session, self.memory_store.as_ref());
        self.overlay_ui.authoring = self.authoring.clone();
        self.workbench
            .sync_runtime_panels(&mut self.session, self.memory_store.as_ref());
        self.overlay_ui.workbench = self.workbench.clone();
        if self.overlay_ui.source_editor.0.text() != self.workbench.editor_buffer {
            self.overlay_ui.source_editor.0 =
                text_editor::Content::with_text(&self.workbench.editor_buffer);
        }
        self.export_modal.sync_from_session(&self.session);
        self.overlay_ui.export_modal = self.export_modal.clone();
        self.product_ui.inspector_visible = self.overlay_ui.inspector_visible();
        self.selected_node = self
            .session
            .selection
            .as_ref()
            .and_then(|s| s.source_key.as_ref().map(SourceKey::canonical));
    }

    fn pull_overlay_drafts(&mut self) {
        self.authoring.ai_prompt = self.overlay_ui.authoring.ai_prompt.clone();
        for (dst, src) in self
            .authoring
            .fields
            .iter_mut()
            .zip(self.overlay_ui.authoring.fields.iter())
        {
            if dst.key == src.key {
                dst.draft = src.draft.clone();
            }
        }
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
        self.export_modal.product_name = self.overlay_ui.export_modal.product_name.clone();
        self.export_modal.output_dir = self.overlay_ui.export_modal.output_dir.clone();
        self.anim_studio.ai_prompt = self.overlay_ui.anim_studio.ai_prompt.clone();
        self.char_studio.gear_prompt = self.overlay_ui.char_studio.gear_prompt.clone();
    }

    /// Drain widget messages emitted by `IcedSurface` passes while enforcing a
    /// strict single receiver per frame.
    pub fn apply_surface_messages(&mut self) -> Result<(), ForgeAppError> {
        self.pull_overlay_drafts();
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
                let path = self.session.project.roots.root.join(DEFAULT_APP_DATA_REL);
                let _ = self.app_data.save(&path);
            }
        }
        self.sync_surfaces();
        Ok(())
    }

    pub fn handle_overlay_msg(&mut self, msg: StudioOverlayMsg) -> Result<(), ForgeAppError> {
        self.pull_overlay_drafts();
        match msg {
            StudioOverlayMsg::SetMode(mode) => {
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
                self.overlay_ui.inspector_open = !self.overlay_ui.inspector_open;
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
                        self.session.confirm_incompatible_reset(None, !is_editor)?;
                        if is_editor {
                            self.workbench.editor_dirty = false;
                            self.workbench.diagnostics.clear();
                            self.workbench.editor_error = None;
                            self.workbench.editor_status = "Saved and restarted.".into();
                        }
                        self.restore_selection_after_edit();
                    }
                }
            }
            StudioOverlayMsg::CancelReset => {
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
                }
            }
            StudioOverlayMsg::ApplyInspectorField(idx) => {
                self.apply_inspector_field(idx)?;
            }
            StudioOverlayMsg::AiPromptChanged(val) => {
                self.authoring.ai_prompt = val;
            }
            StudioOverlayMsg::SetAiScopeTier(tier) => {
                self.authoring.ai_scope_tier = tier;
            }
            StudioOverlayMsg::AskAi => {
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
                self.workbench.set_editor_buffer(val);
            }
            StudioOverlayMsg::SourceEditorAction(_) => {}
            StudioOverlayMsg::SourceEditorSave => {
                let _ = self.workbench.save_source_editor(&mut self.session)?;
                if self.session.live.profile == ProjectProfileKind::Scene2D {
                    self.topdown = TopdownAvSession::start(
                        &self.session.project.source_files,
                        &self.session.project.asset_files,
                    )
                    .ok();
                }
                self.restore_selection_after_edit();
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
                self.workbench
                    .jump_to_diagnostic(&self.session.project, idx);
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
                            self.session
                                .project
                                .asset_files
                                .insert(DEFAULT_GAMEPLAY3D_REL.to_string(), bytes);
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
            self.workbench.editor_dirty = false;
            self.workbench.editor_error = None;
            self.workbench.diagnostics.clear();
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
            self.workbench.editor_dirty = false;
            self.restore_selection_after_edit();
        }
        Ok(ok)
    }

    fn apply_inspector_field(&mut self, idx: usize) -> Result<(), ForgeAppError> {
        if self.session.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let Some(field) = self.authoring.fields.get(idx).cloned() else {
            return Ok(());
        };
        if !field.editable {
            self.authoring.ai_status = "Selected field is read-only.".into();
            return Ok(());
        }
        let trimmed = field.draft.trim().to_string();
        let kind = if trimmed.parse::<i64>().is_ok() || trimmed.parse::<f64>().is_ok() {
            EditKind::SetLiteralNumber(trimmed)
        } else {
            EditKind::SetLiteralString(field.draft.clone())
        };
        self.last_selected_key = Some(field.key.clone());
        let token = format!("inspector-{}-r{}", idx, self.session.project.revision.seq);
        self.session.prepare_and_preview(EditIntent {
            base_revision: self.session.project.revision.clone(),
            target: field.key,
            kind,
            commit_token: token,
        })?;
        match self.session.accept_preview_live(None)? {
            LiveAcceptOutcome::Swapped { .. } => {
                self.restore_selection_after_edit();
                self.authoring.ai_status = format!("Applied `{}` cleanly.", field.label);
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
        self.authoring.scope_modal = None;
        self.pending_scope_revision = None;
        if self.session.dispatcher.mode == InteractionMode::Play {
            self.authoring.ai_status = "AI authoring is disabled in Play mode.".into();
            return;
        }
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
                                    let diffs = build_proposal_diffs(
                                        &self.session.project,
                                        &cand.proposal.edits,
                                    );
                                    let affected_files: Vec<String> = cand
                                        .proposal
                                        .edits
                                        .iter()
                                        .map(|e| e.rel_path.clone())
                                        .collect();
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

    fn sync_tilemap_project_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        for rel in [
            forge_runtime::tilemap2d::DEFAULT_TILESET_REL,
            forge_runtime::tilemap2d::DEFAULT_TILEMAP_REL,
        ] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.session
                    .project
                    .asset_files
                    .insert(rel.to_string(), bytes);
            }
        }
    }

    fn sync_anim_project_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        let sheet_rel = self.anim_studio.doc.spritesheet_path.clone();
        for rel in [
            DEFAULT_ANIM_REL,
            DEFAULT_GENERATED_SHEET_REL,
            sheet_rel.as_str(),
        ] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.session
                    .project
                    .asset_files
                    .insert(rel.to_string(), bytes);
            }
        }
    }

    fn sync_char_project_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        for rel in [
            DEFAULT_CHAR_REL,
            DEFAULT_ITEM_REGISTRY_REL,
            DEFAULT_PAPERDOLL_ATLAS_REL,
        ] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.session
                    .project
                    .asset_files
                    .insert(rel.to_string(), bytes);
            }
        }
        for npc in &self.char_studio.npcs {
            let rel = format!("assets/characters/{}.char.json", npc.id);
            if let Ok(bytes) = std::fs::read(root.join(&rel)) {
                self.session.project.asset_files.insert(rel, bytes);
            }
        }
    }

    fn sync_rig_project_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        for rel in [DEFAULT_RIG_REL, DEFAULT_BAKED_RIG_SHEET_REL] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.session
                    .project
                    .asset_files
                    .insert(rel.to_string(), bytes);
            }
        }
    }

    fn sync_fx_input_assets(&mut self) {
        let root = self.session.project.roots.root.clone();
        for rel in [
            DEFAULT_FX_DOC_REL,
            DEFAULT_INPUT_MAP_REL,
            DEFAULT_AUDIO_MAP_REL,
        ] {
            if let Ok(bytes) = std::fs::read(root.join(rel)) {
                self.session
                    .project
                    .asset_files
                    .insert(rel.to_string(), bytes);
            }
        }
        for binding in &self.fx_studio.audio_doc.bindings {
            if let Ok(bytes) = std::fs::read(root.join(&binding.asset_rel)) {
                let _ = self.audio.load_bytes(&binding.asset_rel, bytes.clone());
                self.session
                    .project
                    .asset_files
                    .insert(binding.asset_rel.clone(), bytes);
            }
        }
        if let Ok(bytes) = std::fs::read(root.join(&self.fx_studio.audio_doc.bgm_asset_rel)) {
            let _ = self
                .audio
                .load_bytes(&self.fx_studio.audio_doc.bgm_asset_rel, bytes.clone());
            self.session
                .project
                .asset_files
                .insert(self.fx_studio.audio_doc.bgm_asset_rel.clone(), bytes);
        }
    }

    fn start_export_bundle_async(&mut self) {
        if self.export_modal.in_flight {
            return;
        }
        if self.session.live.profile == ProjectProfileKind::Scene2D {
            let root = self.session.project.roots.root.clone();
            if self.tilemap.tilemap.tile_count() > 0 || self.tilemap.dirty {
                let _ = self.tilemap.save_all(&root);
            }
            self.sync_tilemap_project_assets();
            let _ = self.anim_studio.save(&root);
            self.sync_anim_project_assets();
            if self.char_studio.has_persisted_character || root.join(DEFAULT_CHAR_REL).is_file() {
                let _ = self.char_studio.save_all(&root);
                self.sync_char_project_assets();
            }
            if self.rig_studio.has_persisted_rig || root.join(DEFAULT_RIG_REL).is_file() {
                let _ = self.rig_studio.save_all(&root);
                self.sync_rig_project_assets();
            }
            if self.fx_studio.has_persisted_fx || root.join(DEFAULT_FX_DOC_REL).is_file() {
                let _ = self.fx_studio.save_fx(&root);
            }
            if self.fx_studio.has_persisted_input
                || self.fx_studio.has_persisted_audio
                || root.join(DEFAULT_INPUT_MAP_REL).is_file()
                || root.join(DEFAULT_AUDIO_MAP_REL).is_file()
            {
                let _ = self.fx_studio.save_input_and_audio(&root);
            }
            self.sync_fx_input_assets();
            let gp_path = root.join(DEFAULT_GAMEPLAY2D_REL);
            if gp_path.is_file() {
                if let Ok(bytes) = std::fs::read(&gp_path) {
                    self.session
                        .project
                        .asset_files
                        .insert(DEFAULT_GAMEPLAY2D_REL.to_string(), bytes);
                }
            }
        } else if self.session.live.profile == ProjectProfileKind::View3d {
            let root = self.session.project.roots.root.clone();
            if self.gameplay3d_studio.has_persisted_doc
                || root.join(DEFAULT_GAMEPLAY3D_REL).is_file()
            {
                let _ = self.gameplay3d_studio.save_to_project(&root);
            }
            let gp3d_path = root.join(DEFAULT_GAMEPLAY3D_REL);
            if gp3d_path.is_file() {
                if let Ok(bytes) = std::fs::read(&gp3d_path) {
                    self.session
                        .project
                        .asset_files
                        .insert(DEFAULT_GAMEPLAY3D_REL.to_string(), bytes);
                }
            }
            let audio_dir = root.join("assets/audio");
            if audio_dir.is_dir() {
                if let Ok(entries) = std::fs::read_dir(&audio_dir) {
                    for ent in entries.flatten() {
                        let p = ent.path();
                        if p.is_file() {
                            if let Ok(bytes) = std::fs::read(&p) {
                                let rel =
                                    format!("assets/audio/{}", ent.file_name().to_string_lossy());
                                self.session.project.asset_files.insert(rel, bytes);
                            }
                        }
                    }
                }
            }
        } else if self.session.live.profile == ProjectProfileKind::UiWidget {
            let root = self.session.project.roots.root.clone();
            let path = root.join(DEFAULT_APP_DATA_REL);
            let _ = self.app_data.save(&path);
            if let Ok(bytes) = std::fs::read(&path) {
                self.session
                    .project
                    .asset_files
                    .insert(DEFAULT_APP_DATA_REL.to_string(), bytes);
            }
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

    fn accept_ai_proposal(&mut self) -> Result<(), ForgeAppError> {
        let Some(prop) = self.authoring.pending_proposal.take() else {
            return Ok(());
        };
        let outcome =
            self.session
                .accept_agent_job_live(&mut self.orchestrator, &prop.job_id, None)?;
        self.authoring.active_job_id = None;
        self.workbench.diagnostics.clear();
        self.workbench.editor_error = None;
        self.workbench.editor_dirty = false;
        match outcome {
            LiveAcceptOutcome::Swapped { .. } => {
                let root = self.session.project.roots.root.clone();
                if prop
                    .affected_files
                    .iter()
                    .any(|p| p == DEFAULT_APP_DATA_REL)
                {
                    self.app_data = AppDataStore::load_or_default(&root.join(DEFAULT_APP_DATA_REL));
                }
                if prop
                    .affected_files
                    .iter()
                    .any(|p| p.contains("tilemap") || p.contains("tileset"))
                {
                    self.tilemap = TileMapEditorState::load_for_project(&root);
                }
                if prop
                    .affected_files
                    .iter()
                    .any(|p| p.contains("fx2d") || p.contains("inputmap") || p.contains("sfx"))
                {
                    self.fx_studio = FxInputStudioState::load_for_project(&root);
                }
                if prop.affected_files.iter().any(|p| p.contains("gameplay2d")) {
                    self.gameplay_doc = load_gameplay2d_doc(&root);
                }
                if prop.affected_files.iter().any(|p| p.contains("gameplay3d")) {
                    self.gameplay3d_studio = Gameplay3dStudioState::load_for_project(&root);
                    self.play_3d_atmosphere = Some(self.gameplay3d_studio.doc.atmosphere);
                    if self.session.dispatcher.mode == InteractionMode::Play {
                        self.play_gameplay_3d = Some(Gameplay3dRuntime::from_doc(
                            self.gameplay3d_studio.doc.clone(),
                        ));
                    }
                }
                self.restore_selection_after_edit();
                self.authoring.ai_status = format!("Accepted proposal `{}` cleanly.", prop.job_id);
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
                if !self.overlay_drawn() {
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
                            } else if let Some(first_editable) = self
                                .session
                                .project
                                .source_index
                                .entries
                                .iter()
                                .find(|e| {
                                    matches!(
                                        e.kind,
                                        SourceEntryKind::ModelField { .. }
                                            | SourceEntryKind::ViewElement { .. }
                                    )
                                })
                                .map(|e| e.key.clone())
                            {
                                let decl = if first_editable.decl.is_empty() {
                                    "App".to_string()
                                } else {
                                    first_editable.decl.clone()
                                };
                                let sel = forge_runtime::Selection {
                                    project_id: self.session.project.revision.project_id.clone(),
                                    revision_seq: self.session.project.revision.seq,
                                    session_id: self.session.live.session_id,
                                    frame_seq: 0,
                                    instance_path: vec![decl],
                                    source_key: Some(first_editable),
                                    is_readonly: false,
                                    readonly_reason: None,
                                };
                                self.session.inspector = Some(self.session.build_inspector(&sel));
                                self.session.selection = Some(sel);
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
                    let target_key = self
                        .session
                        .selection
                        .as_ref()
                        .and_then(|s| s.source_key.clone())
                        .or_else(|| {
                            self.session
                                .project
                                .source_index
                                .entries
                                .iter()
                                .find(|e| matches!(e.kind, SourceEntryKind::ModelField { .. }))
                                .map(|e| e.key.clone())
                        });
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
                if key.eq_ignore_ascii_case("F5") && !*ctrl {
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
                if !self.overlay_drawn() {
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
                if !self.overlay_drawn() {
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
                    self.workbench.set_editor_buffer(text.clone());
                    self.overlay_ui.workbench.set_editor_buffer(text.clone());
                    self.overlay_ui.source_editor.0 = text_editor::Content::with_text(text);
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
                    let path = self.session.project.roots.root.join(DEFAULT_APP_DATA_REL);
                    let _ = self.app_data.save(&path);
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
                        let path = self.session.project.roots.root.join(DEFAULT_APP_DATA_REL);
                        let _ = self.app_data.save(&path);
                        self.product_events_dispatched += 1;
                    }
                } else if self
                    .app_data
                    .dispatch_action(action, &mut self.product_ui.input_drafts)
                {
                    let path = self.session.project.roots.root.join(DEFAULT_APP_DATA_REL);
                    let _ = self.app_data.save(&path);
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

fn dispatch_play_key(
    session: &mut ForgeAppSession,
    key: &str,
    primary_event: Option<&str>,
) -> bool {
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
    primary_event
        .map(|ev| dispatch_product_both(session, ev))
        .unwrap_or(false)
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

fn infer_accent_color(
    project: &forge_project::ForgeProject,
    states: &BTreeMap<String, String>,
) -> (String, [f32; 3]) {
    let mut raw_val = states
        .get("color")
        .or_else(|| states.get("accent"))
        .cloned();
    if raw_val.is_none() {
        for src in project.source_files.values() {
            for line in src.lines() {
                let trimmed = line.trim();
                if (trimmed.contains("color") || trimmed.contains("accent"))
                    && trimmed.contains('=')
                {
                    if let Some((_, rhs)) = trimmed.split_once('=') {
                        let cleaned = rhs.trim().trim_matches('"').trim_matches('\'').to_string();
                        if !cleaned.is_empty() {
                            raw_val = Some(cleaned);
                            break;
                        }
                    }
                }
            }
            if raw_val.is_some() {
                break;
            }
        }
    }

    let name = raw_val.unwrap_or_else(|| "blue".to_string());
    let rgb = match name.to_ascii_lowercase().as_str() {
        "amber" | "orange" | "gold" => [0.85, 0.50, 0.08],
        "red" | "crimson" | "coral" => [0.78, 0.18, 0.22],
        "green" | "emerald" | "teal" => [0.12, 0.58, 0.36],
        "purple" | "violet" => [0.46, 0.24, 0.72],
        _ => [0.16, 0.38, 0.78],
    };
    (name, rgb)
}
