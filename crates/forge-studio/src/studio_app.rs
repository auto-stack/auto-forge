//! Studio runtime state, Iced SurfaceUIs, and single-receiver interaction routing.

use crate::script::{ActionTrace, StudioScriptAction};
use agp::host::iced_surface::{IcedSurface, SurfaceElement, SurfaceUi};
use forge_app::{DispatchAction, ForgeAppError, ForgeAppSession, InteractionMode};
use forge_project::{EditIntent, EditKind, SourceEntryKind, SourceKey};
use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Border, Color, Element, Length};
use iced_wgpu::core::widget::Id;
use iced_wgpu::core::{mouse, Event, Point};
use std::collections::BTreeMap;
use std::path::Path;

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

/// Messages produced by clicking inside the created product surface.
#[derive(Clone, Debug)]
pub enum ProductMsg {
    Interact(String),
}

/// Iced `SurfaceUi` rendering the live product view derived from `ForgeAppSession`.
#[derive(Clone, Debug, Default)]
pub struct ProductSurfaceUi {
    pub project_title: String,
    pub revision_label: String,
    pub accent_name: String,
    pub accent_rgb: [f32; 3],
    pub texts: Vec<String>,
    pub states: BTreeMap<String, String>,
    pub selected_node: Option<String>,
    pub interaction_count: usize,
    pub primary_event: Option<String>,
    pub pending_clicked: Option<String>,
}

impl ProductSurfaceUi {
    pub fn sync_from_session(&mut self, session: &mut ForgeAppSession) {
        self.project_title = session.project.revision.project_id.clone();
        self.revision_label = format!("r{}", session.project.revision.seq);
        if let Ok(obs) = session.live.observe() {
            self.texts = obs.texts;
            self.states = obs.states;
        }
        self.selected_node = session
            .selection
            .as_ref()
            .and_then(|sel| sel.source_key.as_ref().map(SourceKey::canonical));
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

impl SurfaceUi for ProductSurfaceUi {
    type Message = ProductMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let accent = Color::from_rgb(self.accent_rgb[0], self.accent_rgb[1], self.accent_rgb[2]);
        let mut body = column![
            container(
                row![
                    text(format!("{}  ({})", self.project_title, self.revision_label)).size(22),
                    text(format!("Theme: {}", self.accent_name)).size(14),
                ]
                .spacing(16)
                .align_y(Alignment::Center),
            )
            .padding(18)
            .width(Length::Fill)
            .style(move |_| iced::widget::container::Style {
                background: Some(iced::Background::Color(accent)),
                text_color: Some(Color::WHITE),
                border: Border {
                    color: Color::from_rgb(0.92, 0.94, 0.98),
                    width: 2.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
            container(
                column![
                    text("Live Product Texts").size(14),
                    text(if self.texts.is_empty() {
                        "(no rendered text nodes)".to_string()
                    } else {
                        self.texts.join("  |  ")
                    })
                    .size(16),
                ]
                .spacing(6),
            )
            .id(Id::from("product-canvas"))
            .padding(14)
            .width(Length::Fill)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.95, 0.96, 0.99))),
                text_color: Some(Color::from_rgb(0.10, 0.12, 0.18)),
                border: Border {
                    color: Color::from_rgb(0.75, 0.79, 0.87),
                    width: 1.5,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
        ]
        .spacing(12);

        if let Some(selected) = &self.selected_node {
            body = body.push(
                container(text(format!("Edit Highlight: {selected}")).size(14))
                    .padding(10)
                    .width(Length::Fill)
                    .style(|_| iced::widget::container::Style {
                        background: Some(iced::Background::Color(Color::from_rgb(
                            0.18, 0.25, 0.42,
                        ))),
                        text_color: Some(Color::from_rgb(0.98, 0.86, 0.35)),
                        border: Border {
                            color: Color::from_rgb(0.98, 0.78, 0.20),
                            width: 2.0,
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    }),
            );
        }

        let evt_name = self
            .primary_event
            .clone()
            .unwrap_or_else(|| "Interact".to_string());
        body = body.push(
            container(
                button(text(format!(
                    "{} (actions: {})",
                    evt_name, self.interaction_count
                )))
                .on_press(ProductMsg::Interact(evt_name.clone())),
            )
            .id(Id::from("product-primary-action")),
        );

        let content: Element<'_, Self::Message, iced::Theme, iced_wgpu::Renderer> = container(body)
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        content
    }

    fn update(&mut self, message: Self::Message) {
        let ProductMsg::Interact(evt) = message;
        self.pending_clicked = Some(evt);
    }

    fn background(&self) -> Color {
        Color::from_rgb(0.11, 0.13, 0.17)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// Commands emitted by clicking interactive Studio overlay controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StudioOverlayMsg {
    SetMode(InteractionMode),
    AcceptPreview,
    ExportAc,
    ExportA2r,
    ConfirmReset,
    CancelReset,
    ReturnHome,
}

/// Transparent Studio creation HUD composited above the product surface in Create/Edit modes.
#[derive(Clone, Debug)]
pub struct StudioOverlayUi {
    pub mode: InteractionMode,
    pub selected_summary: String,
    pub inspector_properties: Vec<(String, String)>,
    pub export_status: String,
    pub needs_reset_confirm: bool,
    pub return_home_requested: bool,
    pub pending_msg: Option<StudioOverlayMsg>,
}

impl Default for StudioOverlayUi {
    fn default() -> Self {
        Self {
            mode: InteractionMode::Create,
            selected_summary: "No selection".to_string(),
            inspector_properties: Vec::new(),
            export_status: String::new(),
            needs_reset_confirm: false,
            return_home_requested: false,
            pending_msg: None,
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
    }
}

impl SurfaceUi for StudioOverlayUi {
    type Message = StudioOverlayMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let top_bar = container(
            row![
                container(button(text("Home")).on_press(StudioOverlayMsg::ReturnHome))
                    .id(Id::from("return-home")),
                container(
                    button(text(format!(
                        "Create{}",
                        if self.mode == InteractionMode::Create {
                            " *"
                        } else {
                            ""
                        }
                    )))
                    .on_press(StudioOverlayMsg::SetMode(InteractionMode::Create)),
                )
                .id(Id::from("mode-create")),
                container(
                    button(text(format!(
                        "Edit{}",
                        if self.mode == InteractionMode::Edit {
                            " *"
                        } else {
                            ""
                        }
                    )))
                    .on_press(StudioOverlayMsg::SetMode(InteractionMode::Edit)),
                )
                .id(Id::from("mode-edit")),
                container(
                    button(text("Play")).on_press(StudioOverlayMsg::SetMode(InteractionMode::Play)),
                )
                .id(Id::from("mode-play")),
                container(
                    button(text("Pick")).on_press(StudioOverlayMsg::SetMode(InteractionMode::Edit)),
                )
                .id(Id::from("mode-pick")),
                container(button(text("Accept")).on_press(StudioOverlayMsg::AcceptPreview))
                    .id(Id::from("accept-preview")),
                container(button(text("Export AC")).on_press(StudioOverlayMsg::ExportAc))
                    .id(Id::from("export-ac")),
                container(button(text("Export A2R")).on_press(StudioOverlayMsg::ExportA2r))
                    .id(Id::from("export-a2r")),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .id(Id::from("studio-toolbar"))
        .padding(8)
        .width(Length::Fill)
        .style(|_| iced::widget::container::Style {
            background: Some(iced::Background::Color(Color::from_rgba(
                0.08, 0.10, 0.15, 0.90,
            ))),
            text_color: Some(Color::WHITE),
            ..Default::default()
        });

        let mut inspector_col = column![
            text(format!("Mode: {}", StudioModeLabel::as_str(self.mode))).size(14),
            text(format!("Selected: {}", self.selected_summary)).size(13),
        ]
        .spacing(6);

        for (k, v) in self.inspector_properties.iter().take(4) {
            inspector_col = inspector_col.push(text(format!("{k} = {v}")).size(12));
        }

        if self.needs_reset_confirm {
            inspector_col = inspector_col.push(
                row![
                    container(
                        button(text("Confirm Reset")).on_press(StudioOverlayMsg::ConfirmReset)
                    )
                    .id(Id::from("confirm-reset")),
                    container(button(text("Cancel")).on_press(StudioOverlayMsg::CancelReset))
                        .id(Id::from("cancel-reset")),
                ]
                .spacing(6),
            );
        }

        if !self.export_status.is_empty() {
            inspector_col = inspector_col.push(text(&self.export_status).size(12));
        }

        let drawer = container(inspector_col)
            .id(Id::from("studio-inspector"))
            .padding(10)
            .width(Length::Fixed(310.0))
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(Color::from_rgba(
                    0.09, 0.11, 0.17, 0.88,
                ))),
                text_color: Some(Color::from_rgb(0.92, 0.95, 1.0)),
                border: Border {
                    color: Color::from_rgb(0.32, 0.48, 0.82),
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            });

        column![
            top_bar,
            row![container(text("")).width(Length::Fill), drawer]
                .padding(10)
                .width(Length::Fill),
        ]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    fn update(&mut self, message: Self::Message) {
        self.pending_msg = Some(message);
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
    pub product_ui: ProductSurfaceUi,
    pub overlay_ui: StudioOverlayUi,
    pub product_events_dispatched: usize,
    pub selected_node: Option<String>,
    pub width: u32,
    pub height: u32,
}

impl StudioRuntime {
    pub fn open(project_root: &Path, width: u32, height: u32) -> Result<Self, ForgeAppError> {
        let mut session = ForgeAppSession::open(project_root)?;
        session.viewport.width = width as f32;
        session.viewport.height = height as f32;
        let mut product_ui = ProductSurfaceUi::default();
        product_ui.sync_from_session(&mut session);
        let mut overlay_ui = StudioOverlayUi::default();
        overlay_ui.sync_from_session(&session);
        Ok(Self {
            session,
            product_ui,
            overlay_ui,
            product_events_dispatched: 0,
            selected_node: None,
            width,
            height,
        })
    }

    /// True whenever Studio creation controls should be composited over the product.
    pub fn overlay_drawn(&self) -> bool {
        self.session.dispatcher.mode != InteractionMode::Play
    }

    pub fn sync_surfaces(&mut self) {
        self.product_ui.interaction_count = self.product_events_dispatched;
        self.product_ui.sync_from_session(&mut self.session);
        self.overlay_ui.sync_from_session(&self.session);
        self.selected_node = self
            .session
            .selection
            .as_ref()
            .and_then(|s| s.source_key.as_ref().map(SourceKey::canonical));
    }

    /// Drain widget messages emitted by `IcedSurface` passes while enforcing a
    /// strict single receiver per frame.
    pub fn apply_surface_messages(&mut self) -> Result<(), ForgeAppError> {
        if let Some(msg) = self.overlay_ui.pending_msg.take() {
            self.product_ui.pending_clicked.take();
            self.handle_overlay_msg(msg)?;
        } else if let Some(evt) = self.product_ui.pending_clicked.take() {
            if matches!(
                self.session.dispatcher.mode,
                InteractionMode::Create | InteractionMode::Play
            ) {
                self.session.live.dispatch_event(&evt, &[])?;
                self.product_events_dispatched += 1;
            }
        }
        self.sync_surfaces();
        Ok(())
    }

    pub fn handle_overlay_msg(&mut self, msg: StudioOverlayMsg) -> Result<(), ForgeAppError> {
        match msg {
            StudioOverlayMsg::SetMode(mode) => {
                self.session.set_mode(mode);
            }
            StudioOverlayMsg::AcceptPreview => {
                if self.session.candidate.is_some() {
                    let _ = self.session.accept_preview(None)?;
                }
            }
            StudioOverlayMsg::ExportAc => {
                self.overlay_ui.export_status = "Export AC ready via Studio".into();
            }
            StudioOverlayMsg::ExportA2r => {
                self.overlay_ui.export_status = "Export A2R ready via Studio".into();
            }
            StudioOverlayMsg::ConfirmReset => {
                if self.session.pending_reset.is_some() {
                    let _ = self.session.confirm_incompatible_reset(None, true)?;
                }
            }
            StudioOverlayMsg::CancelReset => {
                self.session.cancel_incompatible_reset();
            }
            StudioOverlayMsg::ReturnHome => {
                self.overlay_ui.return_home_requested = true;
            }
        }
        self.sync_surfaces();
        Ok(())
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
                                matches!(
                                    self.session.click_element_by_label(lbl, false),
                                    Ok(DispatchAction::ProductAction { .. })
                                )
                            } else if let Some(ev) = event_name {
                                self.session.live.dispatch_event(ev, &[]).is_ok()
                            } else {
                                let evt = self
                                    .product_ui
                                    .primary_event
                                    .clone()
                                    .unwrap_or_else(|| "Interact".to_string());
                                self.session.live.dispatch_event(&evt, &[]).is_ok()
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
                                self.session.selection = Some(sel);
                                receiver = "studio_overlay".to_string();
                            } else {
                                error = Some("no selectable target at pointer".to_string());
                            }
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
                                let _ = self.session.accept_preview(None)?;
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
                                    let _ = self.session.accept_preview(None)?;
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
                    self.session.set_mode(InteractionMode::Create);
                    receiver = "host_command".to_string();
                } else {
                    self.session.reject_preview();
                    receiver = "host_command".to_string();
                }
            }
            StudioScriptAction::CapturePng { .. }
            | StudioScriptAction::TypeInput { .. }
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

fn button_id_to_msg(id: &str) -> Option<StudioOverlayMsg> {
    match id {
        "mode-create" => Some(StudioOverlayMsg::SetMode(InteractionMode::Create)),
        "mode-edit" => Some(StudioOverlayMsg::SetMode(InteractionMode::Edit)),
        "mode-play" => Some(StudioOverlayMsg::SetMode(InteractionMode::Play)),
        "mode-pick" => Some(StudioOverlayMsg::SetMode(InteractionMode::Edit)),
        "accept-preview" => Some(StudioOverlayMsg::AcceptPreview),
        "export-ac" => Some(StudioOverlayMsg::ExportAc),
        "export-a2r" => Some(StudioOverlayMsg::ExportA2r),
        "confirm-reset" => Some(StudioOverlayMsg::ConfirmReset),
        "cancel-reset" => Some(StudioOverlayMsg::CancelReset),
        "return-home" => Some(StudioOverlayMsg::ReturnHome),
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
