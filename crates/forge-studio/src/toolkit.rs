//! The transient tool strip belongs to the selection. It never participates in product layout.
use crate::icons::{icon, Icon};
use crate::studio_app::{StudioOverlayMsg as Msg, StudioOverlayUi};
use crate::theme::ResolvedThemeTokens;
use agp::host::iced_surface::SurfaceElement;
use forge_app::InteractionMode;
use forge_project::SourceEntryKind;
use forge_runtime::ProjectProfileKind;
use iced::widget::{button, container, row, text, Space};
use iced::{Alignment, Border, Length, Padding};
use iced_wgpu::core::widget::Id;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ToolKind {
    #[default]
    Property,
    Text,
    Button,
    Input,
    List,
    Image,
    Sprite,
    Object,
}

impl ToolKind {
    pub fn resolve(
        profile: ProjectProfileKind,
        tag: Option<&str>,
        entry: Option<&SourceEntryKind>,
    ) -> Self {
        match profile {
            ProjectProfileKind::Scene2D => Self::Sprite,
            ProjectProfileKind::View3d => Self::Object,
            ProjectProfileKind::UiWidget => match tag.or(match entry {
                Some(SourceEntryKind::ViewElement { tag, .. }) => Some(tag.as_str()),
                Some(SourceEntryKind::ViewText { .. }) => Some("text"),
                _ => None,
            }) {
                Some("text") => Self::Text,
                Some("button") => Self::Button,
                Some(
                    "input" | "text_input" | "checkbox" | "toggle" | "switch" | "slider" | "select"
                    | "picker",
                ) => Self::Input,
                Some("list" | "for_each" | "for") => Self::List,
                Some("image") => Self::Image,
                _ => Self::Property,
            },
        }
    }
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Text => ("Text", "Content"),
            Self::Button => ("Button", "Label"),
            Self::Input => ("Control", "Properties"),
            Self::List => ("List", "Binding"),
            Self::Image => ("Image", "Source"),
            Self::Sprite => ("Sprite", "Transform"),
            Self::Object => ("3D object", "Transform"),
            Self::Property => ("Selection", "Properties"),
        }
    }
}

fn place([w, h]: [f32; 2], anchor: Option<[f32; 4]>, width: f32) -> (f32, f32) {
    let [x, y, aw, ah] = anchor.unwrap_or([w * 0.5, 0., 0., 0.]);
    let left = (x + (aw - width) * 0.5).clamp(8., (w - width - 8.).max(8.));
    let below = y + ah + 10.;
    // Prefer vertical placement. A tall projected object can occupy the full
    // height of the viewport even when there is ample room on either side.
    let top = if below + 54. <= h {
        below
    } else if y >= 66. {
        y - 58.
    } else {
        let middle = (y + (ah - 46.) * 0.5).clamp(8., (h - 54.).max(8.));
        if x + aw + 10. + width <= w - 8. {
            return (x + aw + 10., middle);
        }
        if x >= width + 18. {
            return (x - width - 10., middle);
        }
        // When no edge fits, leave the center available for picking.
        if h - y - ah >= y {
            h - 56.
        } else {
            8.
        }
    };
    (left, top.clamp(8., (h - 56.).max(8.)))
}

fn offset<'a>(widget: SurfaceElement<'a, Msg>, left: f32, top: f32) -> SurfaceElement<'a, Msg> {
    container(widget)
        .padding(Padding {
            top,
            left,
            ..Padding::ZERO
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

impl StudioOverlayUi {
    pub fn ai_visible(&self) -> bool {
        // Closing the composer must not discard a proposal or reopen it on a late worker event.
        self.ai_open
    }
    pub fn panel_open(&self) -> bool {
        self.authoring.scope_modal.is_some()
            || self.needs_reset_confirm
            || self.settings_open
            || self.export_modal.open
            || self.studios_menu_open
            || self.tilemap.tileset_modal_open
            || self.tilemap.active_paint
            || self.anim_studio.modal_open
            || self.char_studio.foundry_open
            || self.char_studio.wardrobe_open
            || self.rig_studio.modal_open
            || self.fx_studio.fx_modal_open
            || self.fx_studio.input_modal_open
            || self.gameplay3d_studio.modal_open
    }
    pub fn visible(&self) -> bool {
        self.mode != InteractionMode::Play
            && (self.surface_error.is_some()
                || self.command_open
                || self.has_selection
                || self.has_pending_preview
                || self.workbench.open
                || self.panel_open()
                || self.ai_visible())
    }
    pub fn compact_tools(&self) -> bool {
        self.has_selection
            && self.surface_error.is_none()
            && !self.command_open
            && !self.inspector_visible()
            && !self.ai_visible()
            && !self.panel_open()
            && !self.has_pending_preview
            && !self.workbench.open
    }
    pub fn selection_outline(&self, tokens: &ResolvedThemeTokens) -> SurfaceElement<'_, Msg> {
        let Some([x, y, w, h]) = self.anchor else {
            return Space::new().width(Length::Fill).height(Length::Fill).into();
        };
        let ring = tokens.ring;
        let rim = container(Space::new())
            .width(Length::Fixed(w + 6.))
            .height(Length::Fixed(h + 6.))
            .style(move |_| container::Style {
                border: Border {
                    color: ring,
                    width: 1.5,
                    radius: 6.0.into(),
                },
                ..Default::default()
            });
        offset(rim.into(), (x - 3.).max(0.), (y - 3.).max(0.))
    }
    pub fn toolkit(&self, tokens: &ResolvedThemeTokens) -> SurfaceElement<'_, Msg> {
        let (title, primary) = self.tool_kind.labels();
        let scene = matches!(self.tool_kind, ToolKind::Sprite | ToolKind::Object);
        // Size the surface we actually place. Compact windows keep all actions visible.
        let preferred = match (scene, self.read_only) {
            (true, false) => 366.,
            (true, true) => 320.,
            (false, false) if self.tool_kind == ToolKind::Button => 235.,
            (false, false) => 268.,
            (false, true) => 212.,
        };
        let width = (self.logical_size[0] - 16.).clamp(1., preferred);
        let condensed = width < preferred;
        let action = |glyph: Icon, label: &'static str, id: &'static str, msg: Msg| {
            let t = tokens.clone();
            let ink = match glyph {
                Icon::Spark => t.ring,
                Icon::Close => t.muted_foreground,
                _ => t.foreground,
            };
            let mut content = row![icon(glyph, 18., ink)]
                .align_y(Alignment::Center)
                .spacing(6);
            if !label.is_empty() && !condensed {
                content = content.push(text(label).size(14).color(ink));
            }
            let item = container(
                button(content)
                    .padding([7, 8])
                    .on_press(msg)
                    .style(move |_, status| t.quiet_button(status)),
            )
            .id(Id::from(id));
            if condensed && !label.is_empty() {
                SurfaceElement::from(iced::widget::tooltip(
                    item,
                    text(label).size(13),
                    iced::widget::tooltip::Position::Top,
                ))
            } else {
                item.into()
            }
        };
        let mut tools = row![].align_y(Alignment::Center).spacing(3);
        if !condensed || width >= 260. {
            let color = tokens.border;
            tools = tools
                .push(
                    container(text(title).size(13).color(tokens.muted_foreground)).padding([0, 6]),
                )
                .push(container(Space::new()).width(1).height(18).style(move |_| {
                    container::Style {
                        background: Some(color.into()),
                        ..Default::default()
                    }
                }));
        }
        tools = tools.push(action(
            if scene { Icon::Move } else { Icon::Pencil },
            if self.read_only { "Inspect" } else { primary },
            "inspector-toggle",
            Msg::ToggleInspector,
        ));
        match self.tool_kind {
            ToolKind::Sprite => {
                tools = tools.push(action(
                    Icon::Play,
                    "Animate",
                    "toolkit-animate",
                    Msg::OpenAnimStudio,
                ))
            }
            ToolKind::Object => {
                tools = tools.push(action(
                    Icon::Layers,
                    "Level",
                    "toolkit-level",
                    Msg::OpenGameplay3dStudio,
                ))
            }
            _ => {}
        }
        if !self.read_only {
            tools = tools.push(action(Icon::Spark, "AI", "toolkit-ai", Msg::ToggleAiBar));
        }
        tools = tools.push(Space::new().width(Length::Fill)).push(action(
            Icon::Close,
            "",
            "toolkit-close",
            Msg::DismissToolkit,
        ));
        let t = tokens.clone();
        let strip = container(tools)
            .id(Id::from("studio-toolkit"))
            .width(width)
            .padding([7, 8])
            .style(move |_| t.surface_popover());
        let (left, top) = place(self.logical_size, self.anchor, width);
        offset(strip.into(), left, top)
    }
}

#[test]
fn plan045_flip_and_clamp_at_edges() {
    let (x, y) = place([1024., 700.], Some([960., 650., 50., 30.]), 310.);
    assert!(x >= 8. && x + 310. <= 1016. && y + 48. < 650.);
    let (x, y) = place([1024., 700.], Some([0., 2., 90., 26.]), 245.);
    assert_eq!(x, 8.);
    assert!(y > 28.);
}

#[test]
fn tall_object_uses_a_free_side_before_covering_the_selection() {
    for x in [0., 820.] {
        let (left, top) = place([1024., 540.], Some([x, 0., 200., 540.]), 366.);
        assert!(left >= x + 210. || left + 366. <= x - 10.);
        assert!(left >= 8. && left + 366. <= 1016.);
        assert!(top > 200. && top < 300.);
    }
}
