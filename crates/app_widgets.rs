//! App widget styling shared by the Studio preview and the standalone Player.
//! Each host supplies its own projected node, data, message and theme types.

use super::{contrast_fg_on, progress_bar, AppBox, AppData, AppMsg, AppNode, AppTokens, ID_PREFIX};
use agp::host::iced_surface::SurfaceElement;
use auto_ui_compiler::style::StyleClass;
use iced::widget::canvas::{self, Canvas, Path, Stroke};
use iced::widget::{
    button, checkbox, column, container, mouse_area, opaque, responsive, row, scrollable, stack,
    text, text_input, Space,
};
use iced::{font, Alignment, Background, Border, Color, Font, Length, Padding, Point};
use iced_wgpu::core::widget::Id;

type Control<'a> = SurfaceElement<'a, AppMsg>;

pub(super) fn has(node: &AppNode, name: &str) -> bool {
    node.style
        .as_deref()
        .is_some_and(|style| style.split_whitespace().any(|c| c == name))
}

/// AutoUI accent utilities apply to controls in the declaring subtree.
/// Keep all other palette entries from the project's selected theme.
pub(super) fn accent(node: &AppNode, tokens: &AppTokens) -> Option<AppTokens> {
    let class = node
        .style
        .as_deref()?
        .split_whitespace()
        .find(|c| c.starts_with("accent-"))?;
    let StyleClass::AccentColor(color) = StyleClass::parse_single(class).ok()? else {
        return None;
    };
    let mut local = tokens.clone();
    local.primary = local.resolve_style_color(&color);
    local.primary_foreground = contrast_fg_on(local.primary);
    local.ring = local.primary;
    Some(local)
}

pub(super) fn max_width(node: &AppNode) -> Option<f32> {
    node.style
        .as_deref()?
        .split_whitespace()
        .filter(|c| c.starts_with("max-w-"))
        .find_map(|c| match StyleClass::parse_single(c) {
            Ok(StyleClass::MaxWidth(px)) => Some(px),
            _ => None,
        })
}

pub(super) fn max_height(node: &AppNode) -> Option<f32> {
    node.style
        .as_deref()?
        .split_whitespace()
        .filter(|c| c.starts_with("max-h-"))
        .find_map(|c| match StyleClass::parse_single(c) {
            Ok(StyleClass::MaxHeight(px)) => Some(px),
            _ => None,
        })
}

fn mix(a: Color, b: Color, amount: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * amount,
        a.g + (b.g - a.g) * amount,
        a.b + (b.b - a.b) * amount,
    )
}

fn ink(tokens: &AppTokens) -> Color {
    if tokens.is_dark {
        mix(tokens.foreground, Color::WHITE, 0.8)
    } else {
        mix(tokens.foreground, Color::BLACK, 0.15)
    }
}

fn weight(node: &AppNode) -> Font {
    let weight = if has(node, "font-bold") {
        font::Weight::Bold
    } else if has(node, "font-semibold") {
        font::Weight::Semibold
    } else {
        // The default Windows sans family may resolve a 500 request to a
        // symbol face. Use its regular face for medium and normal labels.
        font::Weight::Normal
    };
    Font {
        weight,
        ..Font::DEFAULT
    }
}

/// Keep flexible fields and their actions on one line when there is room.
/// A wrapped Iced row would otherwise give the field the entire line even
/// at desktop widths. Use the actual parent width, including display scale.
pub(super) fn wrapping_row<'a>(
    children: &'a [AppNode],
    gap: f32,
    render: impl Fn(&'a AppNode) -> Control<'a> + 'a,
) -> Control<'a> {
    let split = children.iter().position(|child| {
        has(child, "w-full") || matches!(child.tag.as_str(), "input" | "text_input")
    });
    let line = move |items: &'a [AppNode]| {
        let mut r = row![].spacing(gap).align_y(Alignment::Center);
        for item in items {
            r = r.push(render(item));
        }
        r
    };
    let Some(split) = split.filter(|_| children.len() > 1) else {
        return line(children).wrap().into();
    };
    responsive(move |size| {
        if size.width >= 520.0 {
            line(children).into()
        } else {
            let (first, second) = children.split_at(split.max(1));
            column![line(first), line(second)].spacing(gap).into()
        }
    })
    .height(Length::Shrink)
    .into()
}

pub(super) fn label<'a>(
    node: &AppNode,
    value: String,
    style: &AppBox,
    tokens: &AppTokens,
) -> Control<'a> {
    let size = node
        .style
        .as_deref()
        .unwrap_or_default()
        .split_whitespace()
        .find_map(|cls| match cls {
            "text-4xl" => Some(36.0),
            "text-5xl" => Some(48.0),
            "text-6xl" => Some(60.0),
            "text-7xl" => Some(72.0),
            "text-8xl" => Some(96.0),
            "text-9xl" => Some(128.0),
            _ => None,
        })
        .or(style.text_size)
        .unwrap_or(15.0);
    let mut txt = text(value)
        .size(size)
        .font(weight(node))
        .shaping(text::Shaping::Auto);
    if size >= 36.0 {
        txt = txt.line_height(text::LineHeight::Relative(1.05));
    }
    if has(node, "text-foreground") && has(node, "font-bold") {
        txt = txt.color(ink(tokens));
    } else if has(node, "text-foreground")
        && (has(node, "font-medium") || has(node, "font-semibold"))
    {
        txt = txt.color(mix(tokens.foreground, ink(tokens), 0.30));
    } else if let Some(c) = style.text_color {
        txt = txt.color(c);
    }
    if has(node, "text-right") {
        txt = txt.width(Length::Fill).align_x(Alignment::End);
    } else if has(node, "text-center") {
        txt = txt.width(Length::Fill).align_x(Alignment::Center);
    }
    if let Some(width) = max_width(node) {
        container(txt).max_width(width).into()
    } else {
        txt.into()
    }
}

pub(super) fn progress<'a>(node: &AppNode, value: f32, tokens: &AppTokens) -> Control<'a> {
    let bar = tokens.primary;
    let track = mix(tokens.card, tokens.foreground, 0.15);
    let rail = progress_bar(0.0..=1.0, value)
        .girth(7.0)
        .style(move |_| progress_bar::Style {
            background: track.into(),
            bar: bar.into(),
            border: Border::default().rounded(6),
        });
    let label = node.label.as_deref().unwrap_or("Progress");
    if label.is_empty() {
        return container(rail)
            .width(Length::Fill)
            .max_width(max_width(node).unwrap_or(f32::INFINITY))
            .into();
    }
    let pct = (value * 100.0).round() as u32;
    row![
        text(format!("{label}: {pct}%"))
            .size(13)
            .color(tokens.foreground),
        container(rail).width(Length::Fixed(150.0)),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

#[derive(Clone, Copy)]
enum TimerIcon {
    Start,
    Pause,
    Reset,
}

struct TimerGlyph(TimerIcon, Color);

impl canvas::Program<AppMsg, iced::Theme, iced_wgpu::Renderer> for TimerGlyph {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &iced_wgpu::Renderer,
        _: &iced::Theme,
        bounds: iced::Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry<iced_wgpu::Renderer>> {
        use iced::{Point, Size};
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.scale(bounds.width / 20.0);
        match self.0 {
            TimerIcon::Start => frame.fill(
                &Path::new(|p| {
                    p.move_to(Point::new(4., 2.));
                    p.line_to(Point::new(17., 10.));
                    p.line_to(Point::new(4., 18.));
                    p.close();
                }),
                self.1,
            ),
            TimerIcon::Pause => {
                for x in [4., 13.] {
                    frame.fill_rectangle(Point::new(x, 2.), Size::new(3., 16.), self.1);
                }
            }
            TimerIcon::Reset => frame.stroke(
                &Path::new(|p| {
                    p.move_to(Point::new(2., 10.));
                    p.bezier_curve_to(
                        Point::new(2., 0.),
                        Point::new(16., 0.),
                        Point::new(17.5, 8.),
                    );
                    p.move_to(Point::new(12., 8.));
                    p.line_to(Point::new(18., 8.));
                    p.line_to(Point::new(18., 2.));
                    p.move_to(Point::new(18., 11.));
                    p.bezier_curve_to(
                        Point::new(17., 20.),
                        Point::new(5., 21.),
                        Point::new(2.5, 13.),
                    );
                }),
                Stroke::default().with_color(self.1).with_width(2.),
            ),
        }
        vec![frame.into_geometry()]
    }
}

pub(super) fn action<'a>(
    node: &AppNode,
    label: String,
    action: &str,
    message: AppMsg,
    style: &AppBox,
    tokens: &AppTokens,
) -> Control<'a> {
    let font_size = style.text_size.unwrap_or(14.0);
    let caption = text(label)
        .size(font_size)
        .font(weight(node))
        .shaping(text::Shaping::Auto);
    let icon = match action
        .strip_prefix("@timer:")
        .and_then(|s| s.split(':').next())
    {
        Some("start") => Some(TimerIcon::Start),
        Some("pause") => Some(TimerIcon::Pause),
        Some("reset") => Some(TimerIcon::Reset),
        _ => None,
    };
    let secondary = has(node, "bg-secondary");
    let foreground = if secondary {
        ink(tokens)
    } else {
        style
            .text_color
            .unwrap_or_else(|| style.bg.map_or(tokens.primary_foreground, contrast_fg_on))
    };
    let content: Control<'a> = if let Some(icon) = icon {
        row![
            Canvas::new(TimerGlyph(icon, foreground))
                .width(font_size)
                .height(font_size),
            caption
        ]
        .spacing(9)
        .align_y(Alignment::Center)
        .into()
    } else {
        caption.into()
    };
    let width = if style.fill_width {
        Length::Fill
    } else {
        Length::Shrink
    };
    let t = tokens.clone();
    let bs = style.clone();
    let mut btn = button(container(content).center_x(width))
        .width(width)
        .on_press(message)
        .style(move |_, status| {
            if bs.bg.is_none() && bs.text_color.is_none() && bs.radius.is_none() {
                return t.button_primary_style(status);
            }
            let base = if secondary {
                mix(t.secondary, t.foreground, 0.05)
            } else {
                bs.bg.unwrap_or(t.primary)
            };
            let background = match status {
                button::Status::Hovered => mix(base, t.foreground, 0.16),
                button::Status::Pressed => mix(base, Color::BLACK, 0.15),
                _ => base,
            };
            button::Style {
                background: Some(background.into()),
                text_color: foreground,
                border: Border {
                    color: bs.border_color.unwrap_or(base),
                    width: bs.border_width.unwrap_or(1.0),
                    radius: bs.radius.unwrap_or(6.0).into(),
                },
                ..Default::default()
            }
        });
    if let Some(padding) = style.padding {
        btn = btn.padding(padding);
    }
    container(btn)
        .width(width)
        .id(Id::from(format!("{ID_PREFIX}-btn-{action}")))
        .into()
}

fn page_id(page: &AppNode) -> &str {
    page.page_id
        .as_deref()
        .or(page.label.as_deref())
        .unwrap_or("page")
}

pub(super) fn tabs<'a>(
    node: &'a AppNode,
    data: &AppData,
    style: &AppBox,
    tokens: &AppTokens,
    render: impl Fn(&'a AppNode) -> Control<'a>,
) -> Control<'a> {
    let pages = node.children.iter().filter(|ch| ch.tag == "page");
    let first = pages.clone().next();
    let active = data
        .get_str("active_page")
        .filter(|id| first.is_none() || pages.clone().any(|p| page_id(p).eq_ignore_ascii_case(id)))
        .or_else(|| first.map(page_id))
        .or_else(|| node.options.first().map(String::as_str))
        .unwrap_or_default();
    let size = style.text_size.unwrap_or(14.0);
    let mut header = row![].spacing(6).align_y(Alignment::Center);
    for pg in pages {
        let id = page_id(pg);
        header = header.push(tab(
            pg.label.as_deref().unwrap_or(id),
            id,
            id.eq_ignore_ascii_case(active),
            size,
            tokens,
        ));
    }
    if first.is_none() {
        for opt in &node.options {
            header = header.push(tab(
                opt,
                opt,
                opt.eq_ignore_ascii_case(active),
                size,
                tokens,
            ));
        }
    }
    // Only the explicit horizontal, space-between layout opts into an
    // inline summary. A right-aligned paragraph normally stays in the body.
    let inline = has(node, "flex-row") && has(node, "justify-between");
    let trailing = |child: &AppNode| inline && child.tag == "text" && has(child, "text-right");
    for child in node.children.iter().filter(|ch| trailing(ch)) {
        header = header.push(render(child));
    }
    let mut content = column![header].spacing(style.gap.unwrap_or(10.0));
    if node.children.iter().any(trailing) {
        content = content.push(iced::widget::rule::horizontal(1));
    }
    for child in &node.children {
        if !trailing(child) && (child.tag != "page" || page_id(child).eq_ignore_ascii_case(active))
        {
            content = content.push(render(child));
        }
    }
    content.into()
}

fn tab<'a>(title: &'a str, id: &str, active: bool, size: f32, tokens: &AppTokens) -> Control<'a> {
    let color = ink(tokens);
    let bg = mix(tokens.card, tokens.primary, 0.38);
    let font = Font {
        weight: if active {
            font::Weight::Semibold
        } else {
            font::Weight::Normal
        },
        ..Font::DEFAULT
    };
    container(
        button(text(title).size(size).font(font))
            .padding([7, 18])
            .on_press(AppMsg::AppAction(format!("@page:{id}")))
            .style(move |_, status| button::Style {
                background: (active || status == button::Status::Hovered)
                    .then_some(Background::Color(bg)),
                text_color: color,
                border: Border::default().rounded(8),
                ..Default::default()
            }),
    )
    .id(Id::from(format!("{ID_PREFIX}-tab-{id}")))
    .into()
}

pub(super) fn input_style(
    tokens: &AppTokens,
    radius: Option<f32>,
    status: text_input::Status,
) -> text_input::Style {
    let mut input = tokens.text_input_style(status);
    if let Some(radius) = radius {
        input.background = mix(tokens.card, tokens.foreground, 0.035).into();
        input.value = ink(tokens);
        input.placeholder = mix(tokens.foreground, ink(tokens), 0.12);
        input.border.radius = radius.into();
        if !matches!(status, text_input::Status::Focused { .. }) {
            input.border.color = mix(tokens.card, tokens.foreground, 0.19);
        }
    }
    input
}

pub(super) fn select<'a>(
    node: &'a AppNode,
    data: &AppData,
    style: &AppBox,
    tokens: &AppTokens,
) -> Control<'a> {
    let field = node
        .bind_field
        .as_deref()
        .or(node.label.as_deref())
        .unwrap_or("filter");
    let current = data
        .get_str(field)
        .or_else(|| node.options.first().map(String::as_str))
        .unwrap_or_default();
    if has(node, "rounded-full") {
        return compact_select(node, field.into(), current.into(), tokens);
    }
    let size = style.text_size.unwrap_or(14.0);
    let color = ink(tokens);
    let base = mix(tokens.card, tokens.foreground, 0.06);
    let primary = tokens.primary;
    let active_ink = tokens.primary_foreground;
    let mut options = row![].spacing(6).align_y(Alignment::Center);
    if let Some(label) = &node.label {
        options = options.push(text(label.as_str()).size(size).color(tokens.foreground));
    }
    for option in &node.options {
        let active = current.eq_ignore_ascii_case(option);
        let button = button(text(option.as_str()).size(size))
            .padding([5, 11])
            .on_press(AppMsg::SelectChanged(field.into(), option.clone()))
            .style(move |_, status| button::Style {
                background: Some(if active { primary } else { base }.into()),
                text_color: if active { active_ink } else { color },
                border: Border::default().rounded(7).width(1).color(
                    if status == button::Status::Hovered {
                        primary
                    } else {
                        Color::TRANSPARENT
                    },
                ),
                ..Default::default()
            });
        options = options
            .push(container(button).id(Id::from(format!("{ID_PREFIX}-select-{field}-{option}"))));
    }
    if has(node, "flex-wrap") {
        options.wrap().into()
    } else {
        options.into()
    }
}

fn compact_select<'a>(
    node: &'a AppNode,
    field: String,
    current: String,
    tokens: &AppTokens,
) -> Control<'a> {
    let id = Id::from(format!("{ID_PREFIX}-select-{field}-{current}"));
    let color = ink(tokens);
    let surface = mix(tokens.card, tokens.foreground, 0.15);
    let index = node.options.iter().position(|v| v == &current).unwrap_or(0);
    let trigger = button(
        row![
            text(current).size(14).width(Length::Fill),
            text("▾").size(14).shaping(text::Shaping::Advanced)
        ]
        .align_y(Alignment::Center),
    )
    .width(98)
    .padding([7, 11])
    .on_press_maybe(
        (!node.options.is_empty()).then(|| AppMsg::ShowSelect(field, node.options.clone(), index)),
    )
    .style(move |_, _| button::Style {
        text_color: color,
        background: Some(surface.into()),
        border: Border::default().rounded(20),
        ..Default::default()
    });
    container(trigger).id(id).into()
}

// IcedSurface rebuilds the tree between update and draw. Keep the open menu
// in the product stack so its visible buttons receive input in both hosts.
#[derive(Clone, Debug, Default)]
pub(crate) struct SelectMenu {
    pub cursor: Point,
    pub active: Option<(String, Vec<String>, usize)>,
}

impl SelectMenu {
    pub fn key(&self, key: &winit::keyboard::Key) -> Option<AppMsg> {
        use winit::keyboard::{Key, NamedKey};
        let (field, values, index) = self.active.as_ref()?;
        let next = match key {
            Key::Named(NamedKey::Escape) => return Some(AppMsg::CloseSelect),
            Key::Named(NamedKey::Enter) => {
                return Some(AppMsg::SelectChanged(
                    field.clone(),
                    values.get(*index)?.clone(),
                ))
            }
            Key::Named(NamedKey::ArrowUp) => index.saturating_sub(1),
            Key::Named(NamedKey::ArrowDown) => (index + 1).min(values.len().saturating_sub(1)),
            _ => return None,
        };
        Some(AppMsg::ShowSelect(field.clone(), values.clone(), next))
    }

    pub fn layer<'a>(&'a self, root: Control<'a>, tokens: &AppTokens) -> Control<'a> {
        // Preserve the root's identity and scroll offset while the menu is open.
        let layers = stack![root];
        let Some((field, options, index)) = self.active.as_ref() else {
            return layers.into();
        };
        let backdrop = mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
            .on_press(AppMsg::CloseSelect)
            .on_scroll(|_| AppMsg::CloseSelect);
        let t = tokens.clone();
        let menu = responsive(move |size| {
            let width = 146.0_f32.min((size.width - 16.).max(1.));
            let full = options.len() as f32 * 30. + 8.;
            let y = self.cursor.y.clamp(0., size.height);
            let below = size.height - y - 28.;
            let above = y - 28.;
            let height = full.min(above.max(below).max(1.));
            let left = (self.cursor.x - width * 0.5).clamp(8., (size.width - width - 8.).max(8.));
            let top = if below > above {
                y + 20.
            } else {
                y - 20. - height
            };
            let mut rows = column![];
            for (i, option) in options.iter().enumerate() {
                let selected = *index == i;
                let (color, muted, primary, on_primary) =
                    (ink(&t), t.secondary, t.primary, t.primary_foreground);
                let item = button(text(option.as_str()).size(14))
                    .width(Length::Fill)
                    .height(30)
                    .padding([5, 10])
                    .style(move |_, status| button::Style {
                        background: if selected {
                            Some(primary.into())
                        } else {
                            (status == button::Status::Hovered).then_some(muted.into())
                        },
                        text_color: if selected { on_primary } else { color },
                        border: Border::default().rounded(6),
                        ..Default::default()
                    })
                    .on_press(AppMsg::SelectChanged(field.clone(), option.clone()));
                rows = rows.push(
                    container(item).id(Id::from(format!("{ID_PREFIX}-option-{field}-{option}"))),
                );
            }
            let (card, edge) = (t.card, t.border);
            let panel = container(scrollable(rows).width(Length::Fill).height(Length::Fill))
                .width(width)
                .height(height)
                .padding(4)
                .style(move |_| container::Style {
                    background: Some(card.into()),
                    border: Border::default().width(1).rounded(9).color(edge),
                    ..Default::default()
                });
            container(opaque(panel))
                .padding(Padding {
                    top: top.max(0.),
                    left,
                    ..Padding::ZERO
                })
                .into()
        });
        layers.push(backdrop).push(menu).into()
    }
}

pub(super) fn list<'a>(
    name: &str,
    data: &AppData,
    style: &AppBox,
    tokens: &AppTokens,
) -> Control<'a> {
    let items = data.filtered_list_items(name);
    let compact = data.get_bool("compact_mode", false);
    let size = data
        .get_f32("font_scale", style.text_size.unwrap_or(16.0))
        .clamp(12.0, 24.0);
    let mut list = column![]
        .spacing(if compact {
            4.0
        } else {
            style.gap.unwrap_or(8.0)
        })
        .width(Length::Fill);
    if items.is_empty() {
        list = list.push(
            text("No items yet.")
                .size(size)
                .color(tokens.muted_foreground),
        );
    }
    let fill = mix(tokens.card, tokens.foreground, 0.035);
    let line = mix(tokens.card, tokens.foreground, 0.12);
    let color = ink(tokens);
    let primary = tokens.primary;
    let primary_fg = tokens.primary_foreground;
    let muted = mix(color, tokens.card, 0.28);
    let destructive = tokens.destructive;
    for item in items {
        let id = &item.id;
        let done = item.done;
        let toggle = format!("@list:toggle:{name}:{id}");
        let check = checkbox(done)
            .label(item.title.clone())
            .size(19)
            .spacing(12)
            .text_size(size)
            .width(Length::Fill)
            .on_toggle(move |_| AppMsg::AppAction(toggle.clone()))
            .style(move |_, _| checkbox::Style {
                background: if done { primary } else { Color::TRANSPARENT }.into(),
                icon_color: primary_fg,
                border: Border::default().rounded(4).width(1.4).color(if done {
                    primary
                } else {
                    muted
                }),
                text_color: Some(if done { muted } else { color }),
            });
        let tag = if item.tag.is_empty() {
            "Tag".into()
        } else {
            item.tag.clone()
        };
        let tag_button = container(
            button(text(tag).size(13))
                .padding([4, 12])
                .on_press(AppMsg::AppAction(format!("@list:cycle_tag:{name}:{id}")))
                .style(move |_, status| button::Style {
                    background: Some(
                        if status == button::Status::Hovered {
                            primary
                        } else {
                            line
                        }
                        .into(),
                    ),
                    text_color: if status == button::Status::Hovered {
                        primary_fg
                    } else {
                        color
                    },
                    border: Border::default().rounded(18),
                    ..Default::default()
                }),
        )
        .id(Id::from(format!("{ID_PREFIX}-list-tag-{id}")));
        let remove = container(
            button(text("×").size(18))
                .padding([0, 5])
                .on_press(AppMsg::AppAction(format!("@list:delete:{name}:{id}")))
                .style(move |_, status| button::Style {
                    text_color: if status == button::Status::Hovered {
                        destructive
                    } else {
                        muted
                    },
                    ..Default::default()
                }),
        )
        .id(Id::from(format!("{ID_PREFIX}-list-del-{id}")));
        list = list.push(
            container(
                row![check, tag_button, remove]
                    .spacing(9)
                    .align_y(Alignment::Center),
            )
            .padding(if compact { [4, 10] } else { [10, 15] })
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(fill.into()),
                border: Border::default().rounded(9).width(1).color(line),
                ..Default::default()
            }),
        );
    }
    list.into()
}
