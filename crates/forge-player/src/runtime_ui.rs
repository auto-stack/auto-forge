//! Windowed (`winit` + `wgpu`) and offscreen (`--smoke-frames`) GPU presentation
//! for cold AC / A2R standalone bundles (`WidgetApp`, `Topdown2d`, `Scene3d`).

use crate::autoui_theme::{contrast_fg_on, PlayerBoxStyle, PlayerThemeTokens};
use crate::{
    check_non_blank_png, is_player_cell_solid, parse_player_cell_key, seed_app_data_path,
    BundleUiPresentation, BundleWidgetNode, ColdAppDataStore, ColdCollectibleKind,
    ColdDebugDrawState, ColdFxDrawState, ColdGameplay2dDrawState, ColdGameplay2dOutcome,
    ColdRuntime, OutputBackend, PlayerError, PlayerSmokeReport, PlayerTileMapDoc, ProductShape,
    SCENE3D_DEFAULT_EYE, SCENE3D_DEFAULT_PIXELS,
};
use agp::audio::AudioEngine;
use agp::host::iced_surface::{IcedSurface, SurfaceElement, SurfaceUi};
use agp::render2d::tileset::TileSetV2;
use agp::renderer::capture::capture_png;
use agp::renderer::composition::{FullScreenBlit, PortalQuadPipeline};
use agp::renderer::{GpuDevice, OffscreenTarget, WindowTarget};
use autographics_auto_driver::authoring::document::Layer;
use autographics_auto_driver::authoring::gfx_host_arms::HostRow;
use glam::Vec3;
use iced::widget::image::Handle as ImageHandle;
use iced::widget::{
    button, canvas, checkbox, column, container, image as iced_image, progress_bar, row,
    scrollable, slider, text, text_input, themer, toggler, Canvas, Space,
};
use iced::{mouse, Alignment, Background, Border, Color, Element, Length, Point, Rectangle, Size};
use iced_wgpu::core::widget::Id;
use iced_wgpu::core::Event;
use iced_wgpu::wgpu;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

pub(crate) fn load_bundle_media(bundle_dir: &Path) -> (BTreeMap<String, ImageHandle>, AudioEngine) {
    let mut sprites = BTreeMap::new();
    let mut audio = AudioEngine::new_default();
    let assets_dir = bundle_dir.join("assets");
    if assets_dir.is_dir() {
        walk_bundle_media(bundle_dir, &assets_dir, &mut sprites, &mut audio);
    }
    (sprites, audio)
}

fn walk_bundle_media(
    root: &Path,
    cur: &Path,
    sprites: &mut BTreeMap<String, ImageHandle>,
    audio: &mut AudioEngine,
) {
    let Ok(entries) = fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_bundle_media(root, &path, sprites, audio);
            continue;
        }
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let lower = rel.to_ascii_lowercase();
        if lower.ends_with(".png") {
            if let Ok(bytes) = fs::read(&path) {
                if let Ok(img) = image::load_from_memory(&bytes) {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    if w > 0 && h > 0 {
                        sprites.insert(rel, ImageHandle::from_rgba(w, h, rgba.into_raw()));
                    }
                }
            }
        } else if lower.ends_with(".wav") || lower.ends_with(".ogg") {
            let _ = audio.load_file(rel, &path);
        }
    }
}

#[derive(Clone, Debug)]
pub enum PlayerUiMsg {
    TriggerHandler(String),
    InputChanged(String, String),
    AppAction(String),
    ToggleBool(String, bool),
    SliderChanged(String, f32),
    SelectChanged(String, String),
}

pub struct PlayerIcedUi {
    pub product_name: String,
    pub backend: OutputBackend,
    pub is_topdown: bool,
    pub scene_node_name: String,
    pub texts: Vec<String>,
    pub handlers: Vec<String>,
    pub input_fields: BTreeMap<String, String>,
    pub rows: Vec<HostRow>,
    pub tick_world: Option<[f32; 2]>,
    pub sprite_handles: BTreeMap<String, ImageHandle>,
    pub pending_dispatches: Vec<String>,
    pub(crate) ui_presentation: Option<BundleUiPresentation>,
    pub(crate) tilemap: Option<PlayerTileMapDoc>,
    pub(crate) tileset: Option<TileSetV2>,
    pub actor_frame: Option<ImageHandle>,
    pub anim_hud: Option<String>,
    pub physics_hud: Option<String>,
    pub(crate) fx_draw: Option<ColdFxDrawState>,
    pub(crate) debug_draw: Option<ColdDebugDrawState>,
    pub(crate) gameplay_draw: Option<ColdGameplay2dDrawState>,
    pub(crate) gameplay_hud: Option<String>,
    pub(crate) camera_pan: Option<[f32; 2]>,
    pub(crate) app_data: ColdAppDataStore,
    pub(crate) app_data_path: PathBuf,
}

fn wrap_player_box<'a, M: 'a>(
    inner: Element<'a, M, iced::Theme, iced_wgpu::Renderer>,
    box_style: &PlayerBoxStyle,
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

fn resolve_player_sprite<'a>(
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

fn render_player_bundle_node<'a>(
    node: &'a BundleWidgetNode,
    texts: &'a [String],
    input_fields: &'a BTreeMap<String, String>,
    app_data: &'a ColdAppDataStore,
    sprites: &'a BTreeMap<String, ImageHandle>,
    tokens: &PlayerThemeTokens,
) -> Element<'a, PlayerUiMsg, iced::Theme, iced_wgpu::Renderer> {
    if let Some(cond) = node.cond.as_deref() {
        if !app_data.eval_condition(cond) {
            return Space::new().height(0).into();
        }
    }
    let box_style = PlayerBoxStyle::from_class_str(node.style.as_deref(), tokens);
    match node.tag.as_str() {
        "if" => {
            let branch = if node
                .cond
                .as_deref()
                .map(|c| app_data.eval_condition(c))
                .unwrap_or(true)
            {
                &node.children
            } else {
                &node.else_children
            };
            let mut c = column![].spacing(box_style.gap.unwrap_or(6.0));
            for child in branch {
                c = c.push(render_player_bundle_node(
                    child,
                    texts,
                    input_fields,
                    app_data,
                    sprites,
                    tokens,
                ));
            }
            wrap_player_box(c.into(), &box_style)
        }
        "col" => {
            let mut c = column![].spacing(box_style.gap.unwrap_or(8.0));
            if let Some(align) = box_style.align_opt() {
                c = c.align_x(align);
            }
            for child in &node.children {
                c = c.push(render_player_bundle_node(
                    child,
                    texts,
                    input_fields,
                    app_data,
                    sprites,
                    tokens,
                ));
            }
            wrap_player_box(c.into(), &box_style)
        }
        "row" => {
            let mut r = row![]
                .spacing(box_style.gap.unwrap_or(8.0))
                .align_y(Alignment::Center);
            for child in &node.children {
                r = r.push(render_player_bundle_node(
                    child,
                    texts,
                    input_fields,
                    app_data,
                    sprites,
                    tokens,
                ));
            }
            wrap_player_box(r.into(), &box_style)
        }
        "card" => {
            let mut c = column![].spacing(box_style.gap.unwrap_or(8.0));
            for child in &node.children {
                c = c.push(render_player_bundle_node(
                    child,
                    texts,
                    input_fields,
                    app_data,
                    sprites,
                    tokens,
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
                c = c.push(render_player_bundle_node(
                    child,
                    texts,
                    input_fields,
                    app_data,
                    sprites,
                    tokens,
                ));
            }
            let sc = scrollable(c)
                .height(Length::Fixed(210.0))
                .width(Length::Fill);
            wrap_player_box(sc.into(), &box_style)
        }
        "tabs" => {
            let pages: Vec<&BundleWidgetNode> =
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
                                .on_press(PlayerUiMsg::AppAction(action))
                                .style(move |_, status| {
                                    if active {
                                        tb.button_primary_style(status)
                                    } else {
                                        button::Style {
                                            background: Some(Background::Color(tb.card)),
                                            text_color: tb.foreground,
                                            border: Border {
                                                color: tb.border,
                                                width: 1.0,
                                                radius: 6.0.into(),
                                            },
                                            ..Default::default()
                                        }
                                    }
                                }),
                        )
                        .id(Id::from(format!("player-tab-{pid}"))),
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
                        out = out.push(render_player_bundle_node(
                            child,
                            texts,
                            input_fields,
                            app_data,
                            sprites,
                            tokens,
                        ));
                    }
                } else {
                    out = out.push(render_player_bundle_node(
                        child,
                        texts,
                        input_fields,
                        app_data,
                        sprites,
                        tokens,
                    ));
                }
            }
            wrap_player_box(out.into(), &box_style)
        }
        "page" => {
            let mut c = column![].spacing(box_style.gap.unwrap_or(8.0));
            for child in &node.children {
                c = c.push(render_player_bundle_node(
                    child,
                    texts,
                    input_fields,
                    app_data,
                    sprites,
                    tokens,
                ));
            }
            wrap_player_box(c.into(), &box_style)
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
                    let tag_col = if item.done {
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
                                .on_toggle(move |_| PlayerUiMsg::AppAction(toggle_act.clone())),
                            Space::new().width(Length::Fill),
                            container(
                                button(text(format!("[{tag_lbl}]")).size(11).color(tag_col))
                                    .padding([2, 6])
                                    .on_press(PlayerUiMsg::AppAction(tag_act))
                                    .style(move |_, _status| button::Style {
                                        background: Some(Background::Color(tb_tag.card)),
                                        text_color: tag_col,
                                        border: Border {
                                            color: tb_tag.border,
                                            width: 1.0,
                                            radius: 5.0.into(),
                                        },
                                        ..Default::default()
                                    }),
                            )
                            .id(Id::from(format!("player-list-tag-{item_id}"))),
                            container(
                                button(text("Del").size(11))
                                    .padding([2, 8])
                                    .on_press(PlayerUiMsg::AppAction(del_act))
                                    .style(move |_, _status| button::Style {
                                        background: Some(Background::Color(tb_del.card)),
                                        text_color: tb_del.foreground,
                                        border: Border {
                                            color: tb_del.border,
                                            width: 1.0,
                                            radius: 5.0.into(),
                                        },
                                        ..Default::default()
                                    }),
                            )
                            .id(Id::from(format!("player-list-del-{item_id}"))),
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
            wrap_player_box(c.into(), &box_style)
        }
        "checkbox" => {
            let field = node
                .bind_field
                .clone()
                .or_else(|| node.label.clone())
                .unwrap_or_else(|| "checked".to_string());
            let checked = app_data.get_bool(&field, false);
            let label = node.label.clone().unwrap_or_else(|| field.clone());
            checkbox(checked)
                .label(label)
                .size(16)
                .text_size(13)
                .on_toggle(move |v| PlayerUiMsg::ToggleBool(field.clone(), v))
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
            toggler(checked)
                .label(label)
                .size(18)
                .text_size(13)
                .on_toggle(move |v| PlayerUiMsg::ToggleBool(field.clone(), v))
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
                    button(text(opt.clone()).size(11))
                        .padding([4, 10])
                        .on_press(PlayerUiMsg::SelectChanged(fk, ov))
                        .style(move |_, status| {
                            if active {
                                tb.button_primary_style(status)
                            } else {
                                button::Style {
                                    background: Some(Background::Color(tb.card)),
                                    text_color: tb.foreground,
                                    border: Border {
                                        color: tb.border,
                                        width: 1.0,
                                        radius: 5.0.into(),
                                    },
                                    ..Default::default()
                                }
                            }
                        }),
                );
            }
            wrap_player_box(r.into(), &box_style)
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
                    PlayerUiMsg::SliderChanged(fk.clone(), v)
                }))
                .width(Length::Fixed(180.0)),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            wrap_player_box(r.into(), &box_style)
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
            wrap_player_box(r.into(), &box_style)
        }
        "image" => {
            if let Some(handle) = resolve_player_sprite(node.src.as_deref(), sprites) {
                wrap_player_box(
                    iced_image(handle.clone())
                        .width(Length::Fixed(32.0))
                        .height(Length::Fixed(32.0))
                        .into(),
                    &box_style,
                )
            } else {
                let fallback = node.label.clone().unwrap_or_else(|| "[img]".to_string());
                wrap_player_box(text(fallback).size(12).into(), &box_style)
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
            let mut txt = text(display).size(box_style.text_size.unwrap_or(16.0));
            if let Some(c) = box_style.text_color {
                txt = txt.color(c);
            }
            wrap_player_box(txt.into(), &box_style)
        }
        "input" | "text_input" => {
            let field_key = node
                .bind_field
                .clone()
                .or_else(|| node.label.clone())
                .unwrap_or_else(|| "input".to_string());
            let placeholder = node
                .placeholder
                .as_deref()
                .or(node.label.as_deref())
                .unwrap_or("Enter text...");
            let current = input_fields
                .get(&field_key)
                .map(String::as_str)
                .unwrap_or("");
            let id_key = format!("player-input-{field_key}");
            let t_in = tokens.clone();
            let submit_action = node.onclick_msg.clone().or_else(|| {
                (field_key == "new_task").then(|| "@list:add:todos:new_task:new_tag".to_string())
            });
            let mut ti = text_input(placeholder, current)
                .on_input(move |s| PlayerUiMsg::InputChanged(field_key.clone(), s))
                .style(move |_, status| t_in.text_input_style(status))
                .padding(8)
                .size(box_style.text_size.unwrap_or(14.0));
            if let Some(sub) = submit_action {
                let sub_msg = if sub.starts_with('@') {
                    PlayerUiMsg::AppAction(sub)
                } else {
                    PlayerUiMsg::TriggerHandler(sub)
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
                PlayerUiMsg::AppAction(msg.clone())
            } else {
                PlayerUiMsg::TriggerHandler(msg.clone())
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
                .id(Id::from(format!("player-btn-{msg}")))
                .into()
        }
        _ => {
            if node.children.is_empty() {
                let fallback = node.label.clone().unwrap_or_default();
                let mut txt = text(fallback).size(box_style.text_size.unwrap_or(14.0));
                if let Some(c) = box_style.text_color {
                    txt = txt.color(c);
                }
                wrap_player_box(txt.into(), &box_style)
            } else {
                let mut c = column![].spacing(box_style.gap.unwrap_or(6.0));
                for child in &node.children {
                    c = c.push(render_player_bundle_node(
                        child,
                        texts,
                        input_fields,
                        app_data,
                        sprites,
                        tokens,
                    ));
                }
                wrap_player_box(c.into(), &box_style)
            }
        }
    }
}

impl PlayerIcedUi {
    fn tokens(&self) -> PlayerThemeTokens {
        match &self.ui_presentation {
            Some(pres) => PlayerThemeTokens::resolve(&pres.theme_family, &pres.theme_mode),
            None => PlayerThemeTokens::resolve("scaffold", "light"),
        }
    }
}

impl SurfaceUi for PlayerIcedUi {
    type Message = PlayerUiMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let backend_label = match self.backend {
            OutputBackend::Ac => "AC Native",
            OutputBackend::A2r => "A2R Native",
            OutputBackend::Av => "AV",
        };
        if self.is_topdown {
            let tokens = PlayerThemeTokens::resolve("stella", "dark");
            let actor = if self.scene_node_name.is_empty() {
                "Actor"
            } else {
                self.scene_node_name.as_str()
            };
            let world_label = self
                .tick_world
                .map(|p| format!("{actor} ({:.2}, {:.2})", p[0], p[1]))
                .unwrap_or_else(|| format!("Entities: {}", self.rows.len()));
            let t_hud = tokens.clone();
            let mut hud_row = row![
                text(format!("{} · {backend_label}", self.product_name)).size(15),
                text(world_label).size(13).color(tokens.muted_foreground),
            ]
            .spacing(16)
            .align_y(Alignment::Center);
            if let Some(phys) = &self.physics_hud {
                hud_row = hud_row.push(text(phys).size(12).color(tokens.primary));
            }
            if let Some(anim) = &self.anim_hud {
                hud_row = hud_row.push(text(anim).size(12).color(tokens.secondary_foreground));
            }
            hud_row = hud_row.push(
                text("WASD Move · R Restart · Esc Quit")
                    .size(12)
                    .color(tokens.muted_foreground),
            );
            let hud = container(hud_row)
                .padding(10)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(Background::Color(Color::from_rgba(
                        t_hud.card.r,
                        t_hud.card.g,
                        t_hud.card.b,
                        0.94,
                    ))),
                    text_color: Some(t_hud.card_foreground),
                    border: Border {
                        color: t_hud.border,
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                });

            let content: SurfaceElement<'_, Self::Message> = column![
                hud,
                container(
                    Canvas::new(PlayerCanvas2d {
                        rows: self.rows.clone(),
                        sprites: self.sprite_handles.clone(),
                        actor_frame: self.actor_frame.clone(),
                        tilemap: self.tilemap.clone(),
                        tileset: self.tileset.clone(),
                        fx_draw: self.fx_draw.clone(),
                        debug_draw: self.debug_draw.clone(),
                        gameplay_draw: self.gameplay_draw.clone(),
                        gameplay_hud: self.gameplay_hud.clone(),
                        camera_pan: self.camera_pan,
                    })
                    .width(Length::Fill)
                    .height(Length::Fill),
                )
                .width(Length::Fill)
                .height(Length::Fill),
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
            return themer(Some(tokens.iced_theme()), content).into();
        }

        let tokens = self.tokens();
        let header_fg = tokens.primary_foreground;
        let t_hdr = tokens.clone();
        let header = container(
            row![
                text(&self.product_name).size(22).color(header_fg),
                text(format!(
                    "{backend_label} · Cold Native · {} ({})",
                    tokens.family_name, tokens.mode_name
                ))
                .size(13)
                .color(header_fg),
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        )
        .padding(16)
        .width(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            background: Some(Background::Color(t_hdr.primary)),
            text_color: Some(t_hdr.primary_foreground),
            border: Border {
                color: t_hdr.border,
                width: 1.5,
                radius: 8.0.into(),
            },
            ..Default::default()
        });

        let has_styled_tree = self
            .ui_presentation
            .as_ref()
            .is_some_and(|p| !p.view_tree.is_empty());

        let mut root_col = column![header].spacing(14);
        if has_styled_tree {
            let tree = &self.ui_presentation.as_ref().unwrap().view_tree;
            let mut styled_col = column![].spacing(10);
            for node in tree {
                styled_col = styled_col.push(render_player_bundle_node(
                    node,
                    &self.texts,
                    &self.input_fields,
                    &self.app_data,
                    &self.sprite_handles,
                    &tokens,
                ));
            }
            if !self.texts.is_empty() {
                let state_line = self.app_data.interpolate_template(&self.texts.join(" | "));
                styled_col = styled_col.push(
                    text(format!("State: {state_line}"))
                        .size(12)
                        .color(tokens.muted_foreground),
                );
            }
            let t_card = tokens.clone();
            root_col = root_col.push(
                container(styled_col)
                    .id(Id::from("player-texts"))
                    .padding(16)
                    .width(Length::Fill)
                    .style(move |_| t_card.surface_card()),
            );
        } else {
            let mut text_col = column![text("Live Product Output")
                .size(14)
                .color(tokens.muted_foreground)]
            .spacing(6);
            if self.texts.is_empty() {
                text_col = text_col.push(text("(ready)").size(18));
            } else {
                for line in &self.texts {
                    text_col = text_col.push(text(line).size(17));
                }
            }

            let t_card = tokens.clone();
            let card = container(text_col)
                .id(Id::from("player-texts"))
                .padding(18)
                .width(Length::Fill)
                .style(move |_| t_card.surface_card());
            root_col = root_col.push(card);

            for (field, val) in &self.input_fields {
                let f_key = field.clone();
                let t_in = tokens.clone();
                root_col = root_col.push(
                    container(
                        text_input(field, val)
                            .on_input(move |s| PlayerUiMsg::InputChanged(f_key.clone(), s))
                            .style(move |_, status| t_in.text_input_style(status))
                            .padding(8),
                    )
                    .id(Id::from(format!("player-input-{field}")))
                    .width(Length::Fill),
                );
            }

            let mut btn_row = row![].spacing(10);
            for h in &self.handlers {
                let t_btn = tokens.clone();
                btn_row = btn_row.push(
                    container(
                        button(text(h.as_str()).size(14))
                            .on_press(PlayerUiMsg::TriggerHandler(h.clone()))
                            .style(move |_, status| t_btn.button_primary_style(status)),
                    )
                    .id(Id::from(format!("player-btn-{h}"))),
                );
            }
            root_col = root_col.push(btn_row);
        }

        let t_root = tokens.clone();
        let content: SurfaceElement<'_, Self::Message> = container(root_col)
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                text_color: Some(t_root.foreground),
                ..Default::default()
            })
            .into();
        themer(Some(tokens.iced_theme()), content).into()
    }

    fn update(&mut self, message: Self::Message) {
        match message {
            PlayerUiMsg::TriggerHandler(msg) => {
                if msg.starts_with('@') {
                    if self.app_data.dispatch_action(&msg, &mut self.input_fields) {
                        let _ = self.app_data.save(&self.app_data_path);
                    }
                } else {
                    self.pending_dispatches.push(msg);
                }
            }
            PlayerUiMsg::InputChanged(field, val) => {
                self.input_fields.insert(field.clone(), val.clone());
                self.app_data.set_str(&field, &val);
                let _ = self.app_data.save(&self.app_data_path);
            }
            PlayerUiMsg::AppAction(act) => {
                if self.app_data.dispatch_action(&act, &mut self.input_fields) {
                    let _ = self.app_data.save(&self.app_data_path);
                }
            }
            PlayerUiMsg::ToggleBool(field, val) => {
                self.app_data.set_bool(&field, val);
                let _ = self.app_data.save(&self.app_data_path);
            }
            PlayerUiMsg::SliderChanged(field, val) => {
                self.app_data.set_f32(&field, val);
                let _ = self.app_data.save(&self.app_data_path);
            }
            PlayerUiMsg::SelectChanged(field, val) => {
                self.app_data.set_str(&field, &val);
                let _ = self.app_data.save(&self.app_data_path);
            }
        }
    }

    fn background(&self) -> Color {
        if self.is_topdown {
            Color::from_rgb(0.06, 0.08, 0.12)
        } else {
            self.tokens().background
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

struct PlayerCanvas2d {
    rows: Vec<HostRow>,
    sprites: BTreeMap<String, ImageHandle>,
    actor_frame: Option<ImageHandle>,
    tilemap: Option<PlayerTileMapDoc>,
    tileset: Option<TileSetV2>,
    fx_draw: Option<ColdFxDrawState>,
    debug_draw: Option<ColdDebugDrawState>,
    gameplay_draw: Option<ColdGameplay2dDrawState>,
    gameplay_hud: Option<String>,
    camera_pan: Option<[f32; 2]>,
}

fn player_tile_fill_color(tile_id: u32, terrain: Option<u8>, solid: bool) -> Color {
    if solid || terrain == Some(2) || (300..400).contains(&tile_id) || (150..200).contains(&tile_id)
    {
        if tile_id == 3 {
            Color::from_rgb(0.14, 0.42, 0.72)
        } else {
            Color::from_rgb(0.38, 0.43, 0.52)
        }
    } else if terrain == Some(1)
        || tile_id == 1
        || (200..300).contains(&tile_id)
        || (100..150).contains(&tile_id)
    {
        Color::from_rgb(0.20, 0.44, 0.28)
    } else {
        Color::from_rgb(0.28, 0.40, 0.48)
    }
}

fn find_player_canvas_sprite<'a>(
    row: &HostRow,
    sprites: &'a BTreeMap<String, ImageHandle>,
) -> Option<&'a ImageHandle> {
    if sprites.is_empty() || row.ordinal != 1 {
        return None;
    }
    sprites
        .iter()
        .find(|(rel, _)| rel.to_ascii_lowercase().contains("atlas"))
        .or_else(|| sprites.iter().next())
        .map(|(_, h)| h)
}

impl<M> canvas::Program<M, iced::Theme, iced_wgpu::Renderer> for PlayerCanvas2d {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced_wgpu::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry<iced_wgpu::Renderer>> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(
            Point::ORIGIN,
            bounds.size(),
            Color::from_rgb(0.06, 0.08, 0.13),
        );

        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for row in self.rows.iter().filter(|r| r.visible) {
            min_x = min_x.min(row.world[0] - row.half[0]);
            max_x = max_x.max(row.world[0] + row.half[0]);
            min_y = min_y.min(row.world[1] - row.half[1]);
            max_y = max_y.max(row.world[1] + row.half[1]);
        }

        if let Some(tilemap) = &self.tilemap {
            let ts = tilemap.tile_size.max(8.0);
            for layer in tilemap.layers.iter().filter(|l| l.visible) {
                for k in layer.cells.keys() {
                    if let Some((cx, cy)) = parse_player_cell_key(k) {
                        let wx = cx as f32 * ts;
                        let wy = cy as f32 * ts;
                        min_x = min_x.min(wx);
                        max_x = max_x.max(wx + ts);
                        min_y = min_y.min(wy);
                        max_y = max_y.max(wy + ts);
                    }
                }
            }
        }

        let (fitted_pan_x, fitted_pan_y, zoom) = if min_x.is_finite() {
            let span_x = (max_x - min_x).max(0.5);
            let span_y = (max_y - min_y).max(0.5);
            let z = ((bounds.width / span_x).min(bounds.height / span_y) * 0.72).clamp(1.0, 96.0);
            ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5, z)
        } else {
            (0.0, 0.0, 24.0)
        };
        let (pan_x, pan_y) = match self.camera_pan {
            Some([cx, cy]) => (cx, cy),
            None => (fitted_pan_x, fitted_pan_y),
        };

        let grid_step = if let Some(tm) = &self.tilemap {
            (tm.tile_size.max(8.0) * zoom).max(16.0)
        } else {
            (zoom * 1.0).max(20.0)
        };
        let grid_stroke = canvas::Stroke::default()
            .with_color(Color::from_rgba(0.32, 0.44, 0.62, 0.22))
            .with_width(1.0);
        let mut gx = (bounds.width * 0.5) % grid_step;
        while gx < bounds.width {
            frame.stroke(
                &canvas::Path::line(Point::new(gx, 0.0), Point::new(gx, bounds.height)),
                grid_stroke,
            );
            gx += grid_step;
        }
        let mut gy = (bounds.height * 0.5) % grid_step;
        while gy < bounds.height {
            frame.stroke(
                &canvas::Path::line(Point::new(0.0, gy), Point::new(bounds.width, gy)),
                grid_stroke,
            );
            gy += grid_step;
        }

        let draw_row = |frame: &mut canvas::Frame<iced_wgpu::Renderer>,
                        row: &HostRow,
                        hero_center: &mut Option<Point>| {
            let cx = bounds.width * 0.5 + (row.world[0] - pan_x) * zoom;
            let cy = bounds.height * 0.5 - (row.world[1] - pan_y) * zoom;
            if row.ordinal == 1 {
                *hero_center = Some(Point::new(cx, cy));
            }
            let w_px = (row.half[0] * 2.0 * zoom).max(10.0);
            let h_px = (row.half[1] * 2.0 * zoom).max(10.0);
            let rect = Rectangle::new(
                Point::new(cx - w_px * 0.5, cy - h_px * 0.5),
                Size::new(w_px, h_px),
            );
            let sprite_opt = if row.ordinal == 1 && self.actor_frame.is_some() {
                self.actor_frame.as_ref()
            } else {
                find_player_canvas_sprite(row, &self.sprites)
            };
            if let Some(sprite) = sprite_opt {
                frame.draw_image(rect, sprite);
            } else {
                let color = if row.ordinal == 1 {
                    Color::from_rgb(0.98, 0.80, 0.22)
                } else if matches!(row.layer, Layer::RenderOnly) {
                    Color::from_rgb(0.28, 0.78, 0.94)
                } else {
                    Color::from_rgb(0.38, 0.54, 0.84)
                };
                frame.fill_rectangle(rect.position(), rect.size(), color);
            }
        };

        let mut hero_center: Option<Point> = None;
        for row in self.rows.iter().filter(|r| r.visible && r.ordinal == 0) {
            draw_row(&mut frame, row, &mut hero_center);
        }

        if let Some(tilemap) = &self.tilemap {
            let ts = tilemap.tile_size.max(8.0);
            let tile_w_px = (ts * zoom).max(4.0);
            let mut order: Vec<&crate::PlayerTileLayer> = tilemap.layers.iter().collect();
            order.sort_by_key(|l| l.z_index);
            for layer in order {
                if !layer.visible {
                    continue;
                }
                for (k, cell) in &layer.cells {
                    let Some((cx, cy)) = parse_player_cell_key(k) else {
                        continue;
                    };
                    let world_cx = (cx as f32 + 0.5) * ts;
                    let world_cy = (cy as f32 + 0.5) * ts;
                    let sx = bounds.width * 0.5 + (world_cx - pan_x) * zoom;
                    let sy = bounds.height * 0.5 - (world_cy - pan_y) * zoom;
                    let top_left = Point::new(sx - tile_w_px * 0.5, sy - tile_w_px * 0.5);
                    let solid = is_player_cell_solid(self.tileset.as_ref(), cell);
                    frame.fill_rectangle(
                        top_left,
                        Size::new(tile_w_px, tile_w_px),
                        player_tile_fill_color(cell.tile_id, cell.terrain, solid),
                    );
                    if solid {
                        frame.stroke(
                            &canvas::Path::rectangle(
                                Point::new(top_left.x + 1.0, top_left.y + 1.0),
                                Size::new((tile_w_px - 2.0).max(1.0), (tile_w_px - 2.0).max(1.0)),
                            ),
                            canvas::Stroke::default()
                                .with_color(Color::from_rgba(0.95, 0.72, 0.30, 0.78))
                                .with_width(1.6),
                        );
                    }
                    if cell.mask > 0 {
                        let notch = (tile_w_px * 0.14).clamp(2.0, 5.0);
                        frame.fill_rectangle(
                            Point::new(sx - notch * 0.5, sy - notch * 0.5),
                            Size::new(notch, notch),
                            Color::from_rgba(1.0, 1.0, 1.0, 0.28),
                        );
                    }
                }
            }
        }

        for row in self.rows.iter().filter(|r| r.visible && r.ordinal != 0) {
            draw_row(&mut frame, row, &mut hero_center);
        }

        if let Some(fx) = &self.fx_draw {
            if fx.ambient_enabled {
                let amb = fx.ambient_rgb;
                let darkness = (1.0 - (amb[0] + amb[1] + amb[2]) / 3.0).clamp(0.0, 0.85);
                if darkness > 0.04 {
                    frame.fill_rectangle(
                        Point::ORIGIN,
                        bounds.size(),
                        Color::from_rgba(
                            (amb[0] * 0.18).clamp(0.0, 0.5),
                            (amb[1] * 0.22).clamp(0.0, 0.5),
                            (amb[2] * 0.36).clamp(0.0, 0.6),
                            (darkness * 0.58).clamp(0.05, 0.52),
                        ),
                    );
                }
            }
            for light in &fx.lights {
                let sx = bounds.width * 0.5 + (light.position[0] * 48.0) * zoom;
                let sy = bounds.height * 0.5 - (light.position[1] * 48.0) * zoom;
                let rad_px = (light.radius * 42.0 * zoom).max(16.0);
                for (mul, alpha) in [(1.0f32, 0.14f32), (0.60, 0.22), (0.28, 0.36)] {
                    frame.fill(
                        &canvas::Path::circle(Point::new(sx, sy), rad_px * mul),
                        Color::from_rgba(
                            light.color[0].clamp(0.0, 1.0),
                            light.color[1].clamp(0.0, 1.0),
                            light.color[2].clamp(0.0, 1.0),
                            (alpha * light.intensity.clamp(0.2, 2.0)).clamp(0.04, 0.55),
                        ),
                    );
                }
            }
            for p in &fx.particles {
                let sx = bounds.width * 0.5 + (p.pos[0]) * zoom;
                let sy = bounds.height * 0.5 - (p.pos[1]) * zoom;
                let col = Color::from_rgba(
                    p.rgba[0].clamp(0.0, 1.0),
                    p.rgba[1].clamp(0.0, 1.0),
                    p.rgba[2].clamp(0.0, 1.0),
                    p.rgba[3].clamp(0.05, 0.98),
                );
                if p.streak {
                    frame.stroke(
                        &canvas::Path::line(Point::new(sx, sy), Point::new(sx + 2.0, sy + 10.0)),
                        canvas::Stroke::default().with_color(col).with_width(1.6),
                    );
                } else {
                    frame.fill(&canvas::Path::circle(Point::new(sx, sy), p.radius), col);
                }
            }
        }

        if let Some(gp) = &self.gameplay_draw {
            let portal_c = Point::new(
                bounds.width * 0.5 + (gp.portal_pos[0] - pan_x) * zoom,
                bounds.height * 0.5 - (gp.portal_pos[1] - pan_y) * zoom,
            );
            let portal_r = (gp.portal_radius * zoom).clamp(10.0, 34.0);
            let portal_col = if gp.portal_unlocked {
                Color::from_rgba(0.24, 0.94, 0.62, 0.88)
            } else {
                Color::from_rgba(0.45, 0.48, 0.56, 0.52)
            };
            frame.fill(&canvas::Path::circle(portal_c, portal_r * 0.72), portal_col);
            frame.stroke(
                &canvas::Path::circle(portal_c, portal_r),
                canvas::Stroke::default()
                    .with_color(if gp.portal_unlocked {
                        Color::from_rgb(0.65, 1.0, 0.82)
                    } else {
                        Color::from_rgb(0.70, 0.74, 0.80)
                    })
                    .with_width(2.4),
            );
            frame.fill_text(canvas::Text {
                content: if gp.portal_unlocked { "EXIT" } else { "LOCKED" }.to_string(),
                position: Point::new(portal_c.x - 18.0, portal_c.y - portal_r - 16.0),
                color: Color::from_rgb(0.95, 0.98, 1.0),
                size: 11.0.into(),
                ..Default::default()
            });

            for item in &gp.collectibles {
                let ic = Point::new(
                    bounds.width * 0.5 + (item.pos[0] - pan_x) * zoom,
                    bounds.height * 0.5 - (item.pos[1] - pan_y) * zoom,
                );
                let ir = (item.radius * zoom).clamp(7.0, 20.0);
                match item.kind {
                    ColdCollectibleKind::Coin => {
                        frame.fill(
                            &canvas::Path::circle(ic, ir),
                            Color::from_rgb(0.98, 0.82, 0.22),
                        );
                        frame.stroke(
                            &canvas::Path::circle(ic, ir),
                            canvas::Stroke::default()
                                .with_color(Color::from_rgb(1.0, 0.95, 0.68))
                                .with_width(1.6),
                        );
                    }
                    ColdCollectibleKind::Key => {
                        frame.fill(
                            &canvas::Path::circle(ic, ir * 0.82),
                            Color::from_rgb(0.35, 0.88, 0.98),
                        );
                        frame.fill_rectangle(
                            Point::new(ic.x - 3.0, ic.y),
                            Size::new(6.0, ir * 0.95),
                            Color::from_rgb(0.62, 0.94, 1.0),
                        );
                    }
                    ColdCollectibleKind::Chest => {
                        let cw = ir * 1.8;
                        let ch = ir * 1.4;
                        frame.fill_rectangle(
                            Point::new(ic.x - cw * 0.5, ic.y - ch * 0.5),
                            Size::new(cw, ch),
                            Color::from_rgb(0.74, 0.48, 0.22),
                        );
                        frame.stroke(
                            &canvas::Path::rectangle(
                                Point::new(ic.x - cw * 0.5, ic.y - ch * 0.5),
                                Size::new(cw, ch),
                            ),
                            canvas::Stroke::default()
                                .with_color(Color::from_rgb(0.96, 0.80, 0.36))
                                .with_width(2.0),
                        );
                    }
                    ColdCollectibleKind::Potion => {
                        frame.fill(
                            &canvas::Path::circle(ic, ir),
                            Color::from_rgb(0.28, 0.92, 0.54),
                        );
                        frame.stroke(
                            &canvas::Path::circle(ic, ir),
                            canvas::Stroke::default()
                                .with_color(Color::from_rgb(0.76, 1.0, 0.86))
                                .with_width(1.8),
                        );
                    }
                }
            }

            for hz in &gp.hazards {
                let hc = Point::new(
                    bounds.width * 0.5 + (hz.pos[0] - pan_x) * zoom,
                    bounds.height * 0.5 - (hz.pos[1] - pan_y) * zoom,
                );
                let hr = (hz.radius * zoom).clamp(8.0, 22.0);
                frame.fill(
                    &canvas::Path::circle(hc, hr),
                    Color::from_rgba(0.92, 0.24, 0.32, 0.90),
                );
                frame.stroke(
                    &canvas::Path::circle(hc, hr),
                    canvas::Stroke::default()
                        .with_color(Color::from_rgb(1.0, 0.62, 0.66))
                        .with_width(1.8),
                );
            }

            for dot in &gp.bursts {
                let dc = Point::new(
                    bounds.width * 0.5 + (dot.pos[0] - pan_x) * zoom,
                    bounds.height * 0.5 - (dot.pos[1] - pan_y) * zoom,
                );
                let col = Color::from_rgba(
                    dot.rgba[0].clamp(0.0, 1.0),
                    dot.rgba[1].clamp(0.0, 1.0),
                    dot.rgba[2].clamp(0.0, 1.0),
                    dot.rgba[3].clamp(0.05, 0.98),
                );
                frame.fill(&canvas::Path::circle(dc, dot.radius.clamp(2.0, 6.0)), col);
            }

            if gp.invuln_active {
                if let Some(hero_c) = hero_center {
                    frame.stroke(
                        &canvas::Path::circle(hero_c, (19.0 * zoom).clamp(14.0, 32.0)),
                        canvas::Stroke::default()
                            .with_color(Color::from_rgba(1.0, 0.94, 0.42, 0.9))
                            .with_width(2.5),
                    );
                }
            }

            if gp.outcome != ColdGameplay2dOutcome::Playing {
                let title = if gp.outcome == ColdGameplay2dOutcome::Victory {
                    "VICTORY!"
                } else {
                    "GAME OVER"
                };
                let subtitle = format!(
                    "Score {}  Relics {}/{}  HP {}/{}  |  Press R to Restart",
                    gp.score, gp.collected_count, gp.total_collectibles, gp.hp, gp.max_hp
                );
                let bw = 420.0f32.min((bounds.width - 36.0).max(260.0));
                let bh = 88.0;
                let bx = (bounds.width - bw) * 0.5;
                let by = 54.0;
                let border_col = if gp.outcome == ColdGameplay2dOutcome::Victory {
                    Color::from_rgb(0.28, 0.92, 0.58)
                } else {
                    Color::from_rgb(0.95, 0.34, 0.38)
                };
                frame.fill_rectangle(
                    Point::new(bx, by),
                    Size::new(bw, bh),
                    Color::from_rgba(0.06, 0.08, 0.14, 0.96),
                );
                frame.stroke(
                    &canvas::Path::rectangle(Point::new(bx, by), Size::new(bw, bh)),
                    canvas::Stroke::default()
                        .with_color(border_col)
                        .with_width(2.2),
                );
                frame.fill_text(canvas::Text {
                    content: title.to_string(),
                    position: Point::new(bx + 22.0, by + 18.0),
                    color: border_col,
                    size: 24.0.into(),
                    ..Default::default()
                });
                frame.fill_text(canvas::Text {
                    content: subtitle,
                    position: Point::new(bx + 22.0, by + 56.0),
                    color: Color::from_rgb(0.92, 0.95, 1.0),
                    size: 13.0.into(),
                    ..Default::default()
                });
            }
        }

        if let Some(hud) = &self.gameplay_hud {
            let hud_w = (hud.len() as f32 * 7.6 + 24.0).clamp(220.0, bounds.width - 24.0);
            frame.fill_rectangle(
                Point::new(14.0, 14.0),
                Size::new(hud_w, 30.0),
                Color::from_rgba(0.06, 0.09, 0.15, 0.86),
            );
            frame.stroke(
                &canvas::Path::rectangle(Point::new(14.0, 14.0), Size::new(hud_w, 30.0)),
                canvas::Stroke::default()
                    .with_color(Color::from_rgb(0.35, 0.62, 0.96))
                    .with_width(1.2),
            );
            frame.fill_text(canvas::Text {
                content: hud.clone(),
                position: Point::new(24.0, 21.0),
                color: Color::from_rgb(0.95, 0.97, 1.0),
                size: 13.0.into(),
                ..Default::default()
            });
        }

        if let Some(dbg) = &self.debug_draw {
            if dbg.enabled {
                for b in &dbg.collider_boxes {
                    let sx = bounds.width * 0.5 + (b[0] - pan_x) * zoom;
                    let sy = bounds.height * 0.5 - (b[1] - pan_y) * zoom;
                    let bw = (b[2] * zoom).max(6.0);
                    let bh = (b[3] * zoom).max(6.0);
                    frame.stroke(
                        &canvas::Path::rectangle(
                            Point::new(sx - bw * 0.5, sy - bh * 0.5),
                            Size::new(bw, bh),
                        ),
                        canvas::Stroke::default()
                            .with_color(Color::from_rgba(0.18, 0.96, 0.56, 0.88))
                            .with_width(1.6),
                    );
                }
                let card_w = (dbg.hud_line.len() as f32 * 6.8 + 20.0)
                    .clamp(220.0, (bounds.width - 28.0).max(220.0));
                let card_x = (bounds.width - card_w - 14.0).max(14.0);
                frame.fill_rectangle(
                    Point::new(card_x, 14.0),
                    Size::new(card_w, 30.0),
                    Color::from_rgba(0.05, 0.08, 0.14, 0.90),
                );
                frame.stroke(
                    &canvas::Path::rectangle(Point::new(card_x, 14.0), Size::new(card_w, 30.0)),
                    canvas::Stroke::default()
                        .with_color(Color::from_rgb(0.24, 0.88, 0.72))
                        .with_width(1.4),
                );
                frame.fill_text(canvas::Text {
                    content: dbg.hud_line.clone(),
                    position: Point::new(card_x + 10.0, 21.0),
                    color: Color::from_rgb(0.34, 0.96, 0.80),
                    size: 11.5.into(),
                    ..Default::default()
                });
            }
        }

        vec![frame.into_geometry()]
    }
}

pub fn check_non_blank_rgba(label: &str, raw: &[u8]) -> Result<(), PlayerError> {
    if raw.len() < 8 {
        return Err(PlayerError::Runtime(format!("{label}: empty pixel buffer")));
    }
    let first = &raw[..4];
    let has_variance = raw
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px.as_slice() != first);
    if !has_variance {
        return Err(PlayerError::Runtime(format!(
            "{label}: GPU rendered uniform/blank solid frame"
        )));
    }
    Ok(())
}

pub(crate) struct OffscreenSmokeSpec {
    pub product_name: String,
    pub backend: OutputBackend,
    pub shape: ProductShape,
    pub asset_licenses: BTreeMap<String, String>,
    pub ui_presentation: Option<BundleUiPresentation>,
    pub bundle_dir: PathBuf,
    pub data_file: Option<PathBuf>,
    pub send_messages: Vec<String>,
    pub app_actions: Vec<String>,
    pub input_script: Vec<(u32, u32, String)>,
    pub tick_secs: f32,
    pub debug_overlay: bool,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
}

pub(crate) fn run_offscreen_smoke_frames(
    spec: OffscreenSmokeSpec,
    mut runtime: ColdRuntime,
    smoke_out: &Path,
) -> Result<PlayerSmokeReport, PlayerError> {
    let OffscreenSmokeSpec {
        product_name,
        backend,
        shape,
        asset_licenses,
        ui_presentation,
        bundle_dir,
        data_file,
        send_messages,
        app_actions,
        input_script,
        tick_secs,
        debug_overlay,
        frames,
        width,
        height,
    } = spec;
    let app_data_path = seed_app_data_path(&bundle_dir, data_file.as_deref());
    let app_data = ColdAppDataStore::load_or_default(&app_data_path);
    let n = frames.max(1);
    let (sprite_handles, mut _audio) = load_bundle_media(&bundle_dir);
    let mut events_dispatched = Vec::new();
    let (texts, tick_world, gameplay_summary, app_summary, png_bytes, rgba_raw) = match &mut runtime
    {
        ColdRuntime::Scene3d(scene) => {
            if scene.has_gameplay() {
                let pw = width.max(320);
                let ph = height.max(240);
                let _ = scene
                    .runtime
                    .resize_surface(scene.session.surface(), [pw as f32, ph as f32]);
                scene.aspect = (pw as f32 / ph as f32).max(0.1);
                let mut prev_r = false;
                for f in 0..n {
                    let mut keys = HashSet::new();
                    for (sf, ef, k) in &input_script {
                        if f >= *sf && f <= *ef {
                            keys.insert(k.clone());
                        }
                    }
                    let r_now = keys.contains("r");
                    if r_now && !prev_r {
                        scene.restart_gameplay()?;
                    }
                    prev_r = r_now;
                    scene.step_gameplay(&keys, 1.0 / 60.0)?;
                    scene
                        .runtime
                        .frame(None, &Default::default())
                        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                }
                let composite = {
                    let gpu = scene.runtime.gpu();
                    let logical = Size::new(pw as f32, ph as f32);
                    let mut hud_surface = IcedSurface::new(gpu, logical, 1.0)
                        .map_err(|e| PlayerError::Runtime(format!("3d hud surface: {e}")))?;
                    let mut hud_ui = Scene3dHudOverlay {
                        gameplay_hud: scene.gameplay_hud(),
                        gameplay_banner: scene.gameplay_banner(),
                    };
                    let _ = hud_surface.frame(&mut hud_ui, &[], mouse::Cursor::Unavailable);
                    let composite_target = OffscreenTarget::new_sampled(gpu, pw, ph)
                        .map_err(|e| PlayerError::Runtime(format!("3d composite target: {e}")))?;
                    let portal = PortalQuadPipeline::new(gpu.device(), OffscreenTarget::FORMAT);
                    let view_3d =
                        scene
                            .runtime
                            .target(scene.session.surface())
                            .ok_or_else(|| {
                                PlayerError::Runtime("Scene3d smoke target missing".into())
                            })?;
                    let mut encoder =
                        gpu.device()
                            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                                label: Some("forge-player 3d gameplay composite"),
                            });
                    {
                        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("forge-player 3d composite pass"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: composite_target.view(),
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
                        let parent_size = [pw as f32, ph as f32];
                        let rect = [0.0, 0.0, parent_size[0], parent_size[1]];
                        portal.draw(
                            gpu.device(),
                            gpu.queue(),
                            &mut pass,
                            view_3d.view(),
                            rect,
                            Some(rect),
                            parent_size,
                        );
                        portal.draw(
                            gpu.device(),
                            gpu.queue(),
                            &mut pass,
                            hud_surface.content(),
                            rect,
                            Some(rect),
                            parent_size,
                        );
                    }
                    gpu.queue().submit([encoder.finish()]);
                    gpu.wait_idle();
                    capture_png(gpu, &composite_target)
                        .map_err(|e| PlayerError::Runtime(format!("capture 3d composite: {e}")))?
                };
                events_dispatched.push("gameplay3d".into());
                (
                    vec![format!(
                        "Scene3d {backend:?} gameplay rendered {n} GPU frames"
                    )],
                    None,
                    scene.gameplay_hud(),
                    None,
                    composite.0,
                    composite.1.into_raw(),
                )
            } else {
                for msg in &send_messages {
                    scene
                        .session
                        .send(&mut scene.runtime, msg)
                        .map_err(PlayerError::Runtime)?;
                    scene
                        .session
                        .advance(&mut scene.runtime, 0.016)
                        .map_err(PlayerError::Runtime)?;
                    scene.apply_glb_overrides()?;
                    events_dispatched.push(msg.clone());
                }
                for _ in 0..n {
                    scene
                        .session
                        .advance(&mut scene.runtime, 0.016)
                        .map_err(PlayerError::Runtime)?;
                    scene.apply_glb_overrides()?;
                    scene
                        .runtime
                        .frame(None, &Default::default())
                        .map_err(|e| PlayerError::Runtime(e.to_string()))?;
                }
                let (_digest, png, _w, _h) = scene
                    .runtime
                    .capture(scene.session.surface(), "smoke")
                    .ok_or_else(|| {
                        PlayerError::Runtime("Scene3d smoke capture returned no frame".into())
                    })?;
                let img = image::load_from_memory(&png)
                    .map_err(|e| PlayerError::Runtime(format!("decode Scene3d PNG: {e}")))?
                    .to_rgba8();
                events_dispatched.push("advance".into());
                (
                    vec![format!("Scene3d {backend:?} rendered {n} GPU frames")],
                    None,
                    None,
                    None,
                    png,
                    img.into_raw(),
                )
            }
        }
        ColdRuntime::Widget(widget) => {
            let gpu = GpuDevice::new()
                .map_err(|e| PlayerError::Runtime(format!("GPU init failed: {e}")))?;
            let logical = Size::new(width.max(320) as f32, height.max(240) as f32);
            let mut surface = IcedSurface::new_borrowed(&gpu, logical, 1.0);
            let target = OffscreenTarget::new_sampled(&gpu, width.max(320), height.max(240))
                .map_err(|e| PlayerError::Runtime(format!("offscreen target failed: {e}")))?;

            let mut ui = PlayerIcedUi {
                product_name: product_name.clone(),
                backend,
                is_topdown: false,
                scene_node_name: String::new(),
                texts: widget.read_texts()?,
                handlers: widget.handlers(),
                input_fields: BTreeMap::new(),
                rows: Vec::new(),
                tick_world: None,
                sprite_handles,
                pending_dispatches: Vec::new(),
                ui_presentation,
                tilemap: None,
                tileset: None,
                actor_frame: None,
                anim_hud: None,
                physics_hud: None,
                fx_draw: None,
                debug_draw: None,
                gameplay_draw: None,
                gameplay_hud: None,
                camera_pan: None,
                app_data,
                app_data_path: app_data_path.clone(),
            };
            if !app_actions.is_empty() {
                for act in &app_actions {
                    if let Some((k, v)) =
                        act.strip_prefix("@kv:set:").and_then(|s| s.split_once('='))
                    {
                        ui.app_data.set_str(k.trim(), v.trim());
                        events_dispatched.push(act.clone());
                    } else if ui.app_data.dispatch_action(act, &mut ui.input_fields) {
                        events_dispatched.push(act.clone());
                    }
                }
                let _ = ui.app_data.save(&ui.app_data_path);
            }
            if tick_secs > 0.0 {
                let finished = ui.app_data.tick_timers(tick_secs);
                if !finished.is_empty() {
                    events_dispatched.push("timer_done".into());
                }
                let _ = ui.app_data.save(&ui.app_data_path);
            }
            if send_messages.is_empty() && app_actions.is_empty() && tick_secs <= 0.0 {
                for idx in 0..n {
                    if idx == 1 {
                        if let Some(first_handler) = ui.handlers.first().cloned() {
                            widget.dispatch(&first_handler)?;
                            events_dispatched.push(first_handler);
                            ui.texts = widget.read_texts()?;
                        }
                    }
                    surface.frame_into(&mut ui, &[], mouse::Cursor::Unavailable, &target);
                }
            } else {
                for msg in &send_messages {
                    widget.dispatch(msg)?;
                    events_dispatched.push(msg.clone());
                }
                ui.texts = widget.read_texts()?;
                for _ in 0..n {
                    surface.frame_into(&mut ui, &[], mouse::Cursor::Unavailable, &target);
                }
            }
            let app_summary = Some(ui.app_data.summary_line());
            let (png, rgba) = capture_png(&gpu, &target)
                .map_err(|e| PlayerError::Runtime(format!("capture PNG failed: {e}")))?;
            (ui.texts, None, None, app_summary, png, rgba.into_raw())
        }
        ColdRuntime::Topdown(topdown) => {
            let gpu = GpuDevice::new()
                .map_err(|e| PlayerError::Runtime(format!("GPU init failed: {e}")))?;
            let logical = Size::new(width.max(320) as f32, height.max(240) as f32);
            let mut surface = IcedSurface::new_borrowed(&gpu, logical, 1.0);
            let target = OffscreenTarget::new_sampled(&gpu, width.max(320), height.max(240))
                .map_err(|e| PlayerError::Runtime(format!("offscreen target failed: {e}")))?;

            let (cam_follow, cam_smooth) = topdown.gameplay_camera_config();
            let initial_pan = cam_follow.then(|| topdown.scout_world().unwrap_or([0.0, 0.0]));

            let mut ui = PlayerIcedUi {
                product_name: product_name.clone(),
                backend,
                is_topdown: true,
                scene_node_name: topdown.scene_node_name().to_string(),
                texts: Vec::new(),
                handlers: Vec::new(),
                input_fields: BTreeMap::new(),
                rows: topdown.rows().to_vec(),
                tick_world: topdown.scout_world(),
                sprite_handles,
                pending_dispatches: Vec::new(),
                ui_presentation: None,
                tilemap: topdown.tilemap().cloned(),
                tileset: topdown.tileset().cloned(),
                actor_frame: topdown
                    .actor_frame_rgba()
                    .map(|(w, h, rgba)| ImageHandle::from_rgba(w, h, rgba)),
                anim_hud: topdown.anim_hud(),
                physics_hud: topdown.physics_hud(),
                fx_draw: topdown.fx_draw_state(),
                debug_draw: debug_overlay.then(|| topdown.debug_draw_state(true, 0.016)),
                gameplay_draw: topdown.gameplay_draw(),
                gameplay_hud: topdown.gameplay_hud(),
                camera_pan: initial_pan,
                app_data,
                app_data_path,
            };
            let mut prev_r = false;
            for f in 0..n {
                let dt = 1.0 / 60.0;
                if input_script.is_empty() {
                    topdown.tick(1.0, 0.0, dt)?;
                } else {
                    let mut keys = HashSet::new();
                    for (sf, ef, k) in &input_script {
                        if f >= *sf && f <= *ef {
                            keys.insert(k.clone());
                        }
                    }
                    let r_now = keys.contains("r");
                    if r_now && !prev_r {
                        topdown.restart()?;
                    }
                    prev_r = r_now;
                    let [ix, iy] = topdown.eval_input_axes(&keys, dt);
                    topdown.tick(ix, iy, dt)?;
                }
                events_dispatched.push("tick".into());
                ui.rows = topdown.rows().to_vec();
                ui.tick_world = topdown.scout_world();
                ui.actor_frame = topdown
                    .actor_frame_rgba()
                    .map(|(w, h, rgba)| ImageHandle::from_rgba(w, h, rgba));
                ui.anim_hud = topdown.anim_hud();
                ui.physics_hud = topdown.physics_hud();
                ui.fx_draw = topdown.fx_draw_state();
                ui.debug_draw = debug_overlay.then(|| topdown.debug_draw_state(true, dt));
                ui.gameplay_draw = topdown.gameplay_draw();
                ui.gameplay_hud = topdown.gameplay_hud();
                if cam_follow {
                    if let (Some(pos), Some(cam)) = (ui.tick_world, ui.camera_pan.as_mut()) {
                        let alpha = (cam_smooth * dt).clamp(0.05, 1.0);
                        cam[0] += (pos[0] - cam[0]) * alpha;
                        cam[1] += (pos[1] - cam[1]) * alpha;
                    }
                }
                surface.frame_into(&mut ui, &[], mouse::Cursor::Unavailable, &target);
            }
            let (png, rgba) = capture_png(&gpu, &target)
                .map_err(|e| PlayerError::Runtime(format!("capture PNG failed: {e}")))?;
            (
                vec![format!("Topdown2D {backend:?} rendered {n} GPU frames")],
                ui.tick_world,
                ui.gameplay_hud.clone(),
                None,
                png,
                rgba.into_raw(),
            )
        }
    };

    check_non_blank_png("smoke-png", &png_bytes)?;
    check_non_blank_rgba("smoke-rgba", &rgba_raw)?;

    if let Some(parent) = smoke_out.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(smoke_out, &png_bytes)?;

    runtime.close();

    Ok(PlayerSmokeReport {
        format: "forge.player-report/1".into(),
        product_name,
        backend,
        shape,
        uses_av_fallback: false,
        asset_licenses,
        texts,
        events_dispatched,
        tick_world,
        gameplay_summary,
        app_summary,
        passed: true,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn run_windowed(
    product_name: String,
    backend: OutputBackend,
    ui_presentation: Option<BundleUiPresentation>,
    bundle_dir: PathBuf,
    data_file: Option<PathBuf>,
    runtime: ColdRuntime,
    width: u32,
    height: u32,
    debug_overlay: bool,
) -> Result<(), PlayerError> {
    let event_loop = EventLoop::new()
        .map_err(|e| PlayerError::Runtime(format!("create winit event loop failed: {e}")))?;
    let mut app = WindowedPlayerApp::new(
        product_name,
        backend,
        ui_presentation,
        bundle_dir,
        data_file,
        runtime,
        width,
        height,
        debug_overlay,
    );
    event_loop
        .run_app(&mut app)
        .map_err(|e| PlayerError::Runtime(format!("window event loop error: {e}")))?;
    Ok(())
}

struct Scene3dHudOverlay {
    gameplay_hud: Option<String>,
    gameplay_banner: Option<(String, bool)>,
}

impl SurfaceUi for Scene3dHudOverlay {
    type Message = PlayerUiMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let mut root_col = column![].padding(12).spacing(12);
        if let Some(hud) = &self.gameplay_hud {
            let badge = container(text(hud).size(13).color(Color::from_rgb(0.95, 0.97, 1.0)))
                .padding([7, 14])
                .style(|_| iced::widget::container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.05, 0.07, 0.11, 0.88))),
                    border: Border {
                        color: Color::from_rgb(0.36, 0.68, 0.98),
                        width: 1.5,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                });
            root_col = root_col.push(badge);
        }
        if let Some((banner_text, is_victory)) = &self.gameplay_banner {
            let is_win = *is_victory;
            let banner = container(
                text(banner_text)
                    .size(18)
                    .color(Color::from_rgb(0.98, 0.99, 1.0)),
            )
            .padding([12, 24])
            .style(move |_| iced::widget::container::Style {
                background: Some(Background::Color(Color::from_rgba(0.05, 0.07, 0.11, 0.92))),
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
            });
            root_col = root_col.push(
                container(banner)
                    .width(Length::Fill)
                    .padding(14)
                    .align_x(iced::alignment::Horizontal::Center),
            );
        }
        container(root_col)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn update(&mut self, _message: Self::Message) {}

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

enum WindowGfx {
    Iced {
        gpu: Box<GpuDevice>,
        surface: Box<IcedSurface>,
        offscreen: Box<OffscreenTarget>,
        target: Box<WindowTarget>,
        blit: FullScreenBlit,
        ui: Box<PlayerIcedUi>,
    },
    Scene3d {
        target: Box<WindowTarget>,
        blit: FullScreenBlit,
        portal: PortalQuadPipeline,
        hud_surface: Box<IcedSurface>,
        hud_ui: Box<Scene3dHudOverlay>,
    },
}

struct WindowedPlayerApp {
    product_name: String,
    backend: OutputBackend,
    ui_presentation: Option<BundleUiPresentation>,
    runtime: Option<ColdRuntime>,
    width: u32,
    height: u32,
    window: Option<Arc<Window>>,
    gfx: Option<WindowGfx>,
    cursor: [f32; 2],
    last_cursor: [f32; 2],
    right_dragging: bool,
    cam_yaw: f32,
    cam_pitch: f32,
    cam_dist: f32,
    cam_target: Vec3,
    cam_dirty: bool,
    sprite_handles: BTreeMap<String, ImageHandle>,
    app_data: ColdAppDataStore,
    app_data_path: PathBuf,
    _audio: AudioEngine,
    pending_events: Vec<Event>,
    pressed_keys: HashSet<String>,
    last_tick: Option<Instant>,
    debug_overlay: bool,
}

impl WindowedPlayerApp {
    #[allow(clippy::too_many_arguments)]
    fn new(
        product_name: String,
        backend: OutputBackend,
        ui_presentation: Option<BundleUiPresentation>,
        bundle_dir: PathBuf,
        data_file: Option<PathBuf>,
        runtime: ColdRuntime,
        width: u32,
        height: u32,
        debug_overlay: bool,
    ) -> Self {
        let (sprite_handles, audio) = load_bundle_media(&bundle_dir);
        let app_data_path = seed_app_data_path(&bundle_dir, data_file.as_deref());
        let app_data = ColdAppDataStore::load_or_default(&app_data_path);
        let default_eye = Vec3::from_array(SCENE3D_DEFAULT_EYE);
        let cam_dist = default_eye.length().max(1.0);
        let cam_pitch = (default_eye.y / cam_dist).asin();
        let cam_yaw = default_eye.z.atan2(default_eye.x);
        Self {
            product_name,
            backend,
            ui_presentation,
            runtime: Some(runtime),
            width: width.max(320),
            height: height.max(240),
            window: None,
            gfx: None,
            cursor: [0.0, 0.0],
            last_cursor: [0.0, 0.0],
            right_dragging: false,
            cam_yaw,
            cam_pitch,
            cam_dist,
            cam_target: Vec3::ZERO,
            cam_dirty: false,
            sprite_handles,
            app_data,
            app_data_path,
            _audio: audio,
            pending_events: Vec::new(),
            pressed_keys: HashSet::new(),
            last_tick: None,
            debug_overlay,
        }
    }

    fn current_scene3d_eye(&self) -> Vec3 {
        let cp = self.cam_pitch.cos();
        self.cam_target
            + Vec3::new(
                self.cam_dist * cp * self.cam_yaw.cos(),
                self.cam_dist * self.cam_pitch.sin(),
                self.cam_dist * cp * self.cam_yaw.sin(),
            )
    }
}

impl ApplicationHandler for WindowedPlayerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let title = self
            .ui_presentation
            .as_ref()
            .and_then(|u| u.window_title.clone())
            .unwrap_or_else(|| self.product_name.clone());
        let attrs = Window::default_attributes()
            .with_title(title)
            .with_inner_size(winit::dpi::LogicalSize::new(
                self.width as f64,
                self.height as f64,
            ));
        let Ok(win) = event_loop.create_window(attrs).map(Arc::new) else {
            event_loop.exit();
            return;
        };
        let size = win.inner_size();
        let scale = win.scale_factor() as f32;
        let pw = size.width.max(1);
        let ph = size.height.max(1);

        let Some(rt) = self.runtime.as_mut() else {
            event_loop.exit();
            return;
        };

        let gfx = match rt {
            ColdRuntime::Scene3d(scene) => {
                let Ok(target) = WindowTarget::new(scene.runtime.gpu(), win.clone(), pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let _ = scene
                    .runtime
                    .resize_surface(scene.session.surface(), [pw as f32, ph as f32]);
                scene.aspect = (pw as f32 / ph as f32).max(0.1);
                let blit = FullScreenBlit::new(scene.runtime.gpu().device(), target.format());
                let portal = PortalQuadPipeline::new(scene.runtime.gpu().device(), target.format());
                let logical = Size::new(pw as f32 / scale, ph as f32 / scale);
                let Ok(hud_surface) = IcedSurface::new(scene.runtime.gpu(), logical, scale) else {
                    event_loop.exit();
                    return;
                };
                let hud_ui = Scene3dHudOverlay {
                    gameplay_hud: scene.gameplay_hud(),
                    gameplay_banner: scene.gameplay_banner(),
                };
                WindowGfx::Scene3d {
                    target: Box::new(target),
                    blit,
                    portal,
                    hud_surface: Box::new(hud_surface),
                    hud_ui: Box::new(hud_ui),
                }
            }
            ColdRuntime::Widget(widget) => {
                let Ok(gpu) = GpuDevice::new() else {
                    event_loop.exit();
                    return;
                };
                let Ok(target) = WindowTarget::new(&gpu, win.clone(), pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let Ok(offscreen) = OffscreenTarget::new_sampled(&gpu, pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let logical = Size::new(pw as f32 / scale, ph as f32 / scale);
                let surface = IcedSurface::new_borrowed(&gpu, logical, scale);
                let blit = FullScreenBlit::new(gpu.device(), target.format());
                let ui = PlayerIcedUi {
                    product_name: self.product_name.clone(),
                    backend: self.backend,
                    is_topdown: false,
                    scene_node_name: String::new(),
                    texts: widget.read_texts().unwrap_or_default(),
                    handlers: widget.handlers(),
                    input_fields: BTreeMap::new(),
                    rows: Vec::new(),
                    tick_world: None,
                    sprite_handles: self.sprite_handles.clone(),
                    pending_dispatches: Vec::new(),
                    ui_presentation: self.ui_presentation.clone(),
                    tilemap: None,
                    tileset: None,
                    actor_frame: None,
                    anim_hud: None,
                    physics_hud: None,
                    fx_draw: None,
                    debug_draw: None,
                    gameplay_draw: None,
                    gameplay_hud: None,
                    camera_pan: None,
                    app_data: self.app_data.clone(),
                    app_data_path: self.app_data_path.clone(),
                };
                WindowGfx::Iced {
                    gpu: Box::new(gpu),
                    surface: Box::new(surface),
                    offscreen: Box::new(offscreen),
                    target: Box::new(target),
                    blit,
                    ui: Box::new(ui),
                }
            }
            ColdRuntime::Topdown(topdown) => {
                let Ok(gpu) = GpuDevice::new() else {
                    event_loop.exit();
                    return;
                };
                let Ok(target) = WindowTarget::new(&gpu, win.clone(), pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let Ok(offscreen) = OffscreenTarget::new_sampled(&gpu, pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let logical = Size::new(pw as f32 / scale, ph as f32 / scale);
                let surface = IcedSurface::new_borrowed(&gpu, logical, scale);
                let blit = FullScreenBlit::new(gpu.device(), target.format());
                let ui = PlayerIcedUi {
                    product_name: self.product_name.clone(),
                    backend: self.backend,
                    is_topdown: true,
                    scene_node_name: topdown.scene_node_name().to_string(),
                    texts: Vec::new(),
                    handlers: Vec::new(),
                    input_fields: BTreeMap::new(),
                    rows: topdown.rows().to_vec(),
                    tick_world: topdown.scout_world(),
                    sprite_handles: self.sprite_handles.clone(),
                    pending_dispatches: Vec::new(),
                    ui_presentation: None,
                    tilemap: topdown.tilemap().cloned(),
                    tileset: topdown.tileset().cloned(),
                    actor_frame: topdown
                        .actor_frame_rgba()
                        .map(|(w, h, rgba)| ImageHandle::from_rgba(w, h, rgba)),
                    anim_hud: topdown.anim_hud(),
                    physics_hud: topdown.physics_hud(),
                    fx_draw: topdown.fx_draw_state(),
                    debug_draw: Some(topdown.debug_draw_state(self.debug_overlay, 0.016)),
                    gameplay_draw: topdown.gameplay_draw(),
                    gameplay_hud: topdown.gameplay_hud(),
                    camera_pan: topdown
                        .gameplay_camera_config()
                        .0
                        .then(|| topdown.scout_world().unwrap_or([0.0, 0.0])),
                    app_data: self.app_data.clone(),
                    app_data_path: self.app_data_path.clone(),
                };
                WindowGfx::Iced {
                    gpu: Box::new(gpu),
                    surface: Box::new(surface),
                    offscreen: Box::new(offscreen),
                    target: Box::new(target),
                    blit,
                    ui: Box::new(ui),
                }
            }
        };

        let _ = SCENE3D_DEFAULT_PIXELS;
        let _ = SCENE3D_DEFAULT_EYE;
        self.window = Some(win);
        self.gfx = Some(gfx);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if let Some(rt) = self.runtime.take() {
                    rt.close();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                let w = size.width.max(1);
                let h = size.height.max(1);
                let scale = self
                    .window
                    .as_ref()
                    .map(|win| win.scale_factor() as f32)
                    .unwrap_or(1.0);
                if let (Some(gfx), Some(rt)) = (self.gfx.as_mut(), self.runtime.as_mut()) {
                    match (gfx, rt) {
                        (
                            WindowGfx::Scene3d {
                                target,
                                hud_surface,
                                ..
                            },
                            ColdRuntime::Scene3d(scene),
                        ) => {
                            let _ = target.handle_resize(scene.runtime.gpu(), w, h);
                            let _ = scene
                                .runtime
                                .resize_surface(scene.session.surface(), [w as f32, h as f32]);
                            scene.aspect = (w as f32 / h as f32).max(0.1);
                            let _ = hud_surface.resize(
                                scene.runtime.gpu(),
                                Size::new(w as f32 / scale, h as f32 / scale),
                            );
                            if scene.has_gameplay() {
                                let _ = scene.apply_gameplay_frame();
                            } else {
                                let _ = scene.apply_glb_overrides();
                            }
                        }
                        (
                            WindowGfx::Iced {
                                gpu,
                                surface,
                                offscreen,
                                target,
                                ..
                            },
                            _,
                        ) => {
                            let _ = target.handle_resize(gpu, w, h);
                            let _ = offscreen.resize(gpu, w, h);
                            let _ =
                                surface.resize(gpu, Size::new(w as f32 / scale, h as f32 / scale));
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let nx = position.x as f32;
                let ny = position.y as f32;
                let dx = nx - self.last_cursor[0];
                let dy = ny - self.last_cursor[1];
                self.cursor = [nx, ny];
                self.last_cursor = [nx, ny];
                if self.right_dragging {
                    if let Some(ColdRuntime::Scene3d(scene)) = self.runtime.as_mut() {
                        if let Some(pw) = scene.play_world.as_mut() {
                            pw.orbit_camera(-dx * 0.008, dy * 0.006);
                            return;
                        }
                    }
                    self.cam_yaw += dx * 0.01;
                    self.cam_pitch = (self.cam_pitch + dy * 0.01).clamp(-1.40, 1.40);
                    self.cam_dirty = true;
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                self.right_dragging = state == ElementState::Pressed;
                self.last_cursor = self.cursor;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let ev = match state {
                    ElementState::Pressed => {
                        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                    }
                    ElementState::Released => {
                        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                    }
                };
                self.pending_events.push(ev);
            }
            WindowEvent::Focused(false) => {
                self.right_dragging = false;
                self.pressed_keys.clear();
                self.last_tick = None;
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let key_id = match &event.logical_key {
                    Key::Character(ch) => Some(ch.to_ascii_lowercase()),
                    Key::Named(NamedKey::ArrowUp) => Some("arrowup".to_string()),
                    Key::Named(NamedKey::ArrowDown) => Some("arrowdown".to_string()),
                    Key::Named(NamedKey::ArrowLeft) => Some("arrowleft".to_string()),
                    Key::Named(NamedKey::ArrowRight) => Some("arrowright".to_string()),
                    Key::Named(NamedKey::Escape) => Some("escape".to_string()),
                    Key::Named(NamedKey::Space) => Some("space".to_string()),
                    Key::Named(NamedKey::Enter) => Some("enter".to_string()),
                    _ => None,
                };
                if event.state == ElementState::Released {
                    if let Some(id) = key_id {
                        self.pressed_keys.remove(&id);
                    }
                    return;
                }
                if event.state != ElementState::Pressed {
                    return;
                }
                if let Some(id) = &key_id {
                    self.pressed_keys.insert(id.clone());
                }
                if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                    if let Some(rt) = self.runtime.take() {
                        rt.close();
                    }
                    event_loop.exit();
                    return;
                }
                if matches!(event.logical_key, Key::Named(NamedKey::F3)) {
                    self.debug_overlay = !self.debug_overlay;
                    return;
                }
                let scene3d_eye = self.current_scene3d_eye();
                match self.runtime.as_mut() {
                    Some(ColdRuntime::Topdown(td)) => {
                        if matches!(&event.logical_key, Key::Character(ch) if ch.eq_ignore_ascii_case("r"))
                        {
                            let _ = td.restart();
                            return;
                        }
                        let (ix, iy) = match &event.logical_key {
                            Key::Character(ch) => match ch.to_ascii_lowercase().as_str() {
                                "w" => (0.0, 1.0),
                                "s" => (0.0, -1.0),
                                "a" => (-1.0, 0.0),
                                "d" => (1.0, 0.0),
                                _ => (0.0, 0.0),
                            },
                            Key::Named(NamedKey::ArrowUp) => (0.0, 1.0),
                            Key::Named(NamedKey::ArrowDown) => (0.0, -1.0),
                            Key::Named(NamedKey::ArrowLeft) => (-1.0, 0.0),
                            Key::Named(NamedKey::ArrowRight) => (1.0, 0.0),
                            _ => (0.0, 0.0),
                        };
                        if ix != 0.0 || iy != 0.0 {
                            let _ = td.tick(ix, iy, 0.016);
                        }
                    }
                    Some(ColdRuntime::Scene3d(scene)) => {
                        if scene.has_gameplay() {
                            if matches!(&event.logical_key, Key::Character(ch) if ch.eq_ignore_ascii_case("r"))
                            {
                                let _ = scene.restart_gameplay();
                            }
                        } else {
                            let fwd = (self.cam_target - scene3d_eye).normalize_or_zero();
                            let right = fwd.cross(Vec3::Y).normalize_or_zero();
                            match &event.logical_key {
                                Key::Character(ch) => match ch.to_ascii_lowercase().as_str() {
                                    "w" => {
                                        self.cam_target += fwd * 0.4;
                                        self.cam_dirty = true;
                                    }
                                    "s" => {
                                        self.cam_target -= fwd * 0.4;
                                        self.cam_dirty = true;
                                    }
                                    "a" => {
                                        self.cam_target -= right * 0.4;
                                        self.cam_dirty = true;
                                    }
                                    "d" => {
                                        self.cam_target += right * 0.4;
                                        self.cam_dirty = true;
                                    }
                                    _ => {}
                                },
                                Key::Named(NamedKey::Space) | Key::Named(NamedKey::Enter) => {
                                    for candidate in ["Sunset", "Pulse", "Action"] {
                                        if scene.session.send(&mut scene.runtime, candidate).is_ok()
                                        {
                                            break;
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => {
                let desired_eye = if self.cam_dirty {
                    Some((self.current_scene3d_eye(), self.cam_target))
                } else {
                    None
                };
                self.cam_dirty = false;
                let (Some(gfx), Some(rt), Some(win)) = (
                    self.gfx.as_mut(),
                    self.runtime.as_mut(),
                    self.window.as_ref(),
                ) else {
                    return;
                };
                let scale = win.scale_factor() as f32;
                let logical_cursor = mouse::Cursor::Available(Point::new(
                    self.cursor[0] / scale,
                    self.cursor[1] / scale,
                ));
                let events = std::mem::take(&mut self.pending_events);

                match (gfx, rt) {
                    (
                        WindowGfx::Scene3d {
                            target,
                            blit,
                            portal,
                            hud_surface,
                            hud_ui,
                        },
                        ColdRuntime::Scene3d(scene),
                    ) => {
                        if scene.has_gameplay() {
                            let now = Instant::now();
                            let dt = self
                                .last_tick
                                .map(|prev| {
                                    now.duration_since(prev).as_secs_f32().clamp(0.001, 0.05)
                                })
                                .unwrap_or(1.0 / 60.0);
                            self.last_tick = Some(now);
                            let _ = scene.step_gameplay(&self.pressed_keys, dt);
                            let _ = scene.runtime.frame(None, &Default::default());
                            hud_ui.gameplay_hud = scene.gameplay_hud();
                            hud_ui.gameplay_banner = scene.gameplay_banner();
                            let _ = hud_surface.frame(hud_ui.as_mut(), &events, logical_cursor);
                            if let Some(off) = scene.runtime.target(scene.session.surface()) {
                                let gpu = scene.runtime.gpu();
                                let win_size = win.inner_size();
                                let parent_size =
                                    [win_size.width.max(1) as f32, win_size.height.max(1) as f32];
                                let rect = [0.0, 0.0, parent_size[0], parent_size[1]];
                                let _ = target.present_frame(gpu, |view| {
                                    let mut encoder = gpu.device().create_command_encoder(
                                        &wgpu::CommandEncoderDescriptor {
                                            label: Some("forge-player 3d gameplay present"),
                                        },
                                    );
                                    {
                                        let mut pass = encoder.begin_render_pass(
                                            &wgpu::RenderPassDescriptor {
                                                label: Some("forge-player 3d gameplay pass"),
                                                color_attachments: &[Some(
                                                    wgpu::RenderPassColorAttachment {
                                                        view,
                                                        resolve_target: None,
                                                        ops: wgpu::Operations {
                                                            load: wgpu::LoadOp::Clear(
                                                                wgpu::Color::BLACK,
                                                            ),
                                                            store: wgpu::StoreOp::Store,
                                                        },
                                                        depth_slice: None,
                                                    },
                                                )],
                                                depth_stencil_attachment: None,
                                                timestamp_writes: None,
                                                occlusion_query_set: None,
                                            },
                                        );
                                        portal.draw(
                                            gpu.device(),
                                            gpu.queue(),
                                            &mut pass,
                                            off.view(),
                                            rect,
                                            Some(rect),
                                            parent_size,
                                        );
                                        portal.draw(
                                            gpu.device(),
                                            gpu.queue(),
                                            &mut pass,
                                            hud_surface.content(),
                                            rect,
                                            Some(rect),
                                            parent_size,
                                        );
                                    }
                                    gpu.queue().submit([encoder.finish()]);
                                });
                            }
                        } else {
                            if let Some((eye, tgt)) = desired_eye {
                                scene.session.set_camera_pose_override(Some((eye, tgt)));
                            }
                            let _ = scene.session.advance(&mut scene.runtime, 0.016);
                            let _ = scene.apply_glb_overrides();
                            let _ = scene.runtime.frame(None, &Default::default());
                            if let Some(off) = scene.runtime.target(scene.session.surface()) {
                                let gpu = scene.runtime.gpu();
                                let _ = target.present_frame(gpu, |view| {
                                    let mut encoder = gpu.device().create_command_encoder(
                                        &wgpu::CommandEncoderDescriptor {
                                            label: Some("forge-player 3d blit"),
                                        },
                                    );
                                    blit.blit(gpu.device(), &mut encoder, view, off.view());
                                    gpu.queue().submit([encoder.finish()]);
                                });
                            }
                        }
                    }
                    (
                        WindowGfx::Iced {
                            gpu,
                            surface,
                            offscreen,
                            target,
                            blit,
                            ui,
                        },
                        ColdRuntime::Widget(widget),
                    ) => {
                        if ui.app_data.has_running_timers() {
                            let now = Instant::now();
                            let dt = self
                                .last_tick
                                .map(|prev| {
                                    now.duration_since(prev).as_secs_f32().clamp(0.001, 0.25)
                                })
                                .unwrap_or(1.0 / 60.0);
                            self.last_tick = Some(now);
                            let finished = ui.app_data.tick_timers(dt);
                            if !finished.is_empty() {
                                let _ = ui.app_data.save(&ui.app_data_path);
                            }
                        } else {
                            self.last_tick = None;
                        }
                        surface.frame_into(ui.as_mut(), &events, logical_cursor, offscreen);
                        for msg in ui.pending_dispatches.drain(..) {
                            let _ = widget.dispatch(&msg);
                        }
                        ui.texts = widget.read_texts().unwrap_or_default();
                        let _ = target.present_frame(gpu, |view| {
                            let mut encoder = gpu.device().create_command_encoder(
                                &wgpu::CommandEncoderDescriptor {
                                    label: Some("forge-player widget blit"),
                                },
                            );
                            blit.blit(gpu.device(), &mut encoder, view, offscreen.view());
                            gpu.queue().submit([encoder.finish()]);
                        });
                    }
                    (
                        WindowGfx::Iced {
                            gpu,
                            surface,
                            offscreen,
                            target,
                            blit,
                            ui,
                        },
                        ColdRuntime::Topdown(topdown),
                    ) => {
                        let now = Instant::now();
                        let dt = self
                            .last_tick
                            .map(|prev| now.duration_since(prev).as_secs_f32().clamp(0.001, 0.05))
                            .unwrap_or(1.0 / 60.0);
                        self.last_tick = Some(now);
                        let [ix, iy] = topdown.eval_input_axes(&self.pressed_keys, dt);
                        if ix != 0.0
                            || iy != 0.0
                            || topdown.anim_hud().is_some()
                            || topdown.gameplay_draw().is_some()
                        {
                            let _ = topdown.tick(ix, iy, dt);
                        }
                        ui.rows = topdown.rows().to_vec();
                        ui.tick_world = topdown.scout_world();
                        ui.actor_frame = topdown
                            .actor_frame_rgba()
                            .map(|(w, h, rgba)| ImageHandle::from_rgba(w, h, rgba));
                        ui.anim_hud = topdown.anim_hud();
                        ui.physics_hud = topdown.physics_hud();
                        ui.fx_draw = topdown.fx_draw_state();
                        ui.debug_draw = Some(topdown.debug_draw_state(self.debug_overlay, dt));
                        ui.gameplay_draw = topdown.gameplay_draw();
                        ui.gameplay_hud = topdown.gameplay_hud();
                        let (cam_follow, cam_smooth) = topdown.gameplay_camera_config();
                        if cam_follow {
                            if let Some(pos) = ui.tick_world {
                                let cam = ui.camera_pan.get_or_insert(pos);
                                let alpha = (cam_smooth * dt).clamp(0.05, 1.0);
                                cam[0] += (pos[0] - cam[0]) * alpha;
                                cam[1] += (pos[1] - cam[1]) * alpha;
                            }
                        }
                        surface.frame_into(ui.as_mut(), &events, logical_cursor, offscreen);
                        let _ = target.present_frame(gpu, |view| {
                            let mut encoder = gpu.device().create_command_encoder(
                                &wgpu::CommandEncoderDescriptor {
                                    label: Some("forge-player 2d blit"),
                                },
                            );
                            blit.blit(gpu.device(), &mut encoder, view, offscreen.view());
                            gpu.queue().submit([encoder.finish()]);
                        });
                    }
                    _ => {}
                }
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
