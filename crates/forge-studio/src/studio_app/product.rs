//! The product surface, its live control tree and product-only input messages.

use super::*;
use iced::widget::column;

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
    pub(super) tree_session: Option<u64>,
    fallback_accent: String,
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
            sprite_cache_rev: u64::MAX,
            tree_session: None,
            fallback_accent: String::new(),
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
    pub(super) fn has_pending_input(&self) -> bool {
        self.pending_clicked.is_some()
            || self.pending_input.is_some()
            || self.pending_app_action.is_some()
            || self.pending_bool.is_some()
            || self.pending_slider.is_some()
            || self.pending_select.is_some()
    }

    /// Returns true when revision-dependent project metadata needs refreshing.
    pub fn sync_from_session(&mut self, session: &mut ForgeAppSession) -> bool {
        self.profile = session.live.profile;
        self.viewport = session.viewport;
        // The verified tree belongs to the runtime session. Live values,
        // selection and the viewport are refreshed independently below.
        let revision_changed = self.tree_session != Some(session.live.session_id)
            || self.sprite_cache_rev != session.project.revision.seq
            || self.project_title != session.project.revision.project_id;
        if revision_changed {
            self.tree_session = Some(session.live.session_id);
            self.project_title = session.project.revision.project_id.clone();
            self.revision_label = format!("r{}", session.project.revision.seq);
            self.view_tree = session.live.view_tree().to_vec();
            self.sprite_handles = decode_png_sprites(&session.project.asset_files);
            self.sprite_cache_rev = session.project.revision.seq;
            let (fam_opt, mode_opt) =
                extract_project_theme_directive(&session.project.source_files);
            self.theme_family = fam_opt.unwrap_or_else(|| "scaffold".to_string());
            self.theme_mode = mode_opt.unwrap_or_else(|| "light".to_string());
            self.primary_event = session
                .project
                .source_index
                .entries
                .iter()
                .find_map(|e| match &e.kind {
                    SourceEntryKind::Handler { msg } => Some(msg.clone()),
                    _ => None,
                });
            self.fallback_accent = project_accent(&session.project);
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
        let (accent_name, accent_rgb) = infer_accent_color(&self.fallback_accent, &self.states);
        self.accent_name = accent_name;
        self.accent_rgb = accent_rgb;
        revision_changed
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
    if let Some(cond) = node.cond.as_deref().filter(|_| node.tag != "if") {
        if !app_data.eval_condition(cond, states) {
            return Space::new().height(0).into();
        }
    }
    let box_style = AutoUiBoxStyle::from_class_str(node.style.as_deref(), tokens);
    let element: SurfaceElement<'_, ProductMsg> = match node.tag.as_str() {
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
                text(format!("{label}: {pct}%"))
                    .size(12)
                    .color(tokens.foreground),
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
            let label = node.label.as_deref().unwrap_or_default();
            let template = (label.contains("#{") || label.contains("${"))
                .then(|| app_data.interpolate_template(label))
                .filter(|v| v != label);
            let display = template.unwrap_or_else(|| {
                let value = node
                    .text_index
                    .and_then(|idx| texts.get(idx))
                    .map_or(label, String::as_str);
                if value.contains("#{") || value.contains("${") {
                    app_data.interpolate_template(value)
                } else {
                    value.to_string()
                }
            });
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
    };
    if matches!(
        node.tag.as_str(),
        "row" | "col" | "card" | "if" | "page" | "scroll" | "scrollable"
    ) {
        element
    } else {
        container(element)
            .id(crate::product_pick::component_id(node))
            .into()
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
        let mut live_card_col = column![].spacing(8);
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
        }
        let fg = prod_tokens.foreground;
        let content: SurfaceElement<'_, Self::Message> = container(live_card_col)
            .style(move |_| container::Style {
                text_color: Some(fg),
                ..Default::default()
            })
            .id(Id::from("product-canvas"))
            .width(Length::Fill)
            .height(Length::Fill)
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

fn project_accent(project: &forge_project::ForgeProject) -> String {
    for src in project.source_files.values() {
        for line in src.lines() {
            let trimmed = line.trim();
            if (trimmed.contains("color") || trimmed.contains("accent")) && trimmed.contains('=') {
                if let Some((_, rhs)) = trimmed.split_once('=') {
                    let cleaned = rhs.trim().trim_matches('"').trim_matches('\'').to_string();
                    if !cleaned.is_empty() {
                        return cleaned;
                    }
                }
            }
        }
    }

    "blue".into()
}

fn infer_accent_color(fallback: &str, states: &BTreeMap<String, String>) -> (String, [f32; 3]) {
    let name = states
        .get("color")
        .or_else(|| states.get("accent"))
        .cloned()
        .unwrap_or_else(|| fallback.to_string());
    let rgb = match name.to_ascii_lowercase().as_str() {
        "amber" | "orange" | "gold" => [0.85, 0.50, 0.08],
        "red" | "crimson" | "coral" => [0.78, 0.18, 0.22],
        "green" | "emerald" | "teal" => [0.12, 0.58, 0.36],
        "purple" | "violet" => [0.46, 0.24, 0.72],
        _ => [0.16, 0.38, 0.78],
    };
    (name, rgb)
}
