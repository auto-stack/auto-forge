use super::art;
use super::{LauncherMsg as Msg, LauncherSurfaceUi, PrototypeKind, ResolvedThemeTokens as Tokens};
use crate::icons::{icon, Icon};
use agp::host::iced_surface::SurfaceElement;
use iced::widget::{button, column, container, row, scrollable, stack, text, text_input, Space};
use iced::{
    font, Alignment, Background, Border, Color, Font, Length, Padding, Shadow, Size, Vector,
};
use iced_wgpu::core::widget::Id;

pub(super) type Element<'a> = SurfaceElement<'a, Msg>;
pub(super) const BOLD: Font = Font {
    weight: font::Weight::Bold,
    ..Font::DEFAULT
};
pub(super) const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};

pub(super) fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::from_rgb(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
    )
}

pub(super) fn ghost(t: &Tokens, status: button::Status) -> button::Style {
    button::Style {
        text_color: t.foreground,
        background: match status {
            button::Status::Hovered => Some(t.secondary.into()),
            button::Status::Pressed => Some(t.accent.into()),
            _ => None,
        },
        border: Border {
            radius: 9.0.into(),
            ..Border::default()
        },
        ..Default::default()
    }
}

pub(super) fn bare_input(t: &Tokens, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border::default(),
        ..t.text_input_style(status)
    }
}

impl LauncherSurfaceUi {
    pub(super) fn layout(&self, t: &Tokens, size: Size) -> Element<'_> {
        let front: Element<'_> = if self.show_projects || self.show_settings {
            self.dialog(t, size)
        } else {
            let scale = (size.width / 1588.).clamp(0.74, 1.12);
            let margin = if size.width < 600. { 12. } else { 36. * scale };
            let header = self.header(t, scale, size.width);
            let body = self.home(t, size, margin);
            let body = container(scrollable(container(body).center_x(Length::Fill)))
                .padding(Padding {
                    left: margin,
                    right: margin,
                    bottom: (size.height * 0.04).min(44.),
                    ..Padding::ZERO
                })
                .center(Length::Fill);
            column![header, body]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        };
        let ink = t.foreground;
        let backdrop = if t.is_dark {
            t.primary
        } else {
            t.muted_foreground
        };
        container(stack![art::grid(backdrop), front])
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                text_color: Some(ink),
                ..Default::default()
            })
            .into()
    }

    fn header(&self, t: &Tokens, scale: f32, width: f32) -> Element<'static> {
        let narrow = width < 570.;
        let nav = |symbol: Icon, label: &'static str, id: &'static str, action: Msg| {
            let theme = t.clone();
            let mut contents = row![icon(symbol, 26. * scale, t.foreground)]
                .spacing(13. * scale)
                .align_y(Alignment::Center);
            if !narrow {
                contents = contents.push(text(label).size(20. * scale));
            }
            container(
                button(contents)
                    .padding([10., 12. * scale])
                    .on_press(action)
                    .style(move |_, status| ghost(&theme, status)),
            )
            .id(Id::from(id))
        };
        let mut header = row![
            art::Icon::Logo.draw(39. * scale, t.primary),
            text("AutoForge").font(BOLD).size(30. * scale),
        ]
        .spacing(13. * scale)
        .align_y(Alignment::Center);
        let ready = self.prefer_remote_provider && self.remote_available;
        if width >= 395. {
            let badge = if ready {
                "Online"
            } else if self.prefer_remote_provider && width > 680. {
                "Offline · No API key"
            } else {
                "Offline"
            };
            header = header
                .push(Space::new().width(4. * scale))
                .push(art::Icon::Dot.draw(
                    10. * scale,
                    if ready { t.success } else { t.muted_foreground },
                ))
                .push(text(badge).size(19. * scale).color(t.muted_foreground));
        }
        header = header
            .push(Space::new().width(Length::Fill))
            .push(nav(
                Icon::Folder,
                "Projects",
                "launcher-projects-toggle",
                Msg::ToggleProjects,
            ))
            .push(nav(
                Icon::Settings,
                "Settings",
                "launcher-settings-toggle",
                Msg::ToggleSettings,
            ));
        container(header)
            .padding(Padding {
                top: 18. * scale,
                bottom: 18. * scale,
                left: if narrow { 15. } else { 43. * scale },
                right: if narrow { 8. } else { 27. * scale },
            })
            .width(Length::Fill)
            .into()
    }

    fn home(&self, t: &Tokens, size: Size, margin: f32) -> Element<'_> {
        let extra = if self.trial.is_some() {
            164.
        } else if self.trial_in_flight
            || !self.status_message.is_empty()
            || !self.recent_entries.is_empty()
        {
            68.
        } else {
            0.
        };
        let width = (size.width * 0.62)
            .clamp(730., 1020.)
            .min(((size.height - extra) * 1.25).max(525.))
            .min((size.width - 2. * margin).max(1.))
            .floor();
        let scale = width / 972.;
        let narrow = width < 485.;
        let gap = (18. * scale).max(7.);
        let card_height = (248. * scale).max(92.);
        let kind = |kind: PrototypeKind, label: &'static str, id: &'static str| {
            let active = self.selected_kind == kind;
            let illustration =
                art::illustration(kind, active.then_some((t.primary, t.primary_foreground)));
            let caption = container(text(label).size((27. * scale).max(12.)).font(BOLD))
                .padding(Padding {
                    bottom: card_height * 0.105,
                    ..Padding::ZERO
                })
                .center_x(Length::Fill)
                .align_bottom(Length::Fill);
            let theme = t.clone();
            container(
                button(stack![illustration, caption])
                    .width(Length::Fill)
                    .height(card_height)
                    .padding(0)
                    .on_press(Msg::SelectKind(kind))
                    .style(move |_, status| {
                        let hover =
                            matches!(status, button::Status::Hovered | button::Status::Pressed);
                        let tint = match (active, hover) {
                            (true, true) => 0.091,
                            (true, false) => 0.057,
                            (false, true) => 0.028,
                            (false, false) => 0.,
                        };
                        let surface = mix(
                            theme.card,
                            theme.primary,
                            if theme.is_dark { tint } else { tint * 1.8 },
                        );
                        button::Style {
                            background: Some(surface.into()),
                            text_color: theme.card_foreground,
                            border: Border {
                                color: if active {
                                    theme.primary
                                } else if hover {
                                    mix(theme.border, theme.primary, 0.36)
                                } else {
                                    theme.border
                                },
                                width: if active { 2. } else { 1.3 },
                                radius: (18. * scale).max(10.).into(),
                            },
                            shadow: Shadow {
                                offset: Vector::new(0., 4.),
                                blur_radius: 15.,
                                color: Color::BLACK.scale_alpha(if theme.is_dark {
                                    0.18
                                } else {
                                    0.055
                                }),
                            },
                            ..Default::default()
                        }
                    }),
            )
            .id(Id::from(id))
            .width(Length::Fill)
        };
        let kinds = row![
            kind(PrototypeKind::App, "App", "kind-app"),
            kind(PrototypeKind::Game2D, "2D Game", "kind-game2d"),
            kind(PrototypeKind::Game3D, "3D Game", "kind-game3d"),
        ]
        .spacing(gap)
        .width(Length::Fill);
        let prompt_size = (24. * scale).max(14.);
        let prompt_theme = t.clone();
        let input = text_input(
            if narrow {
                "Describe your idea…"
            } else {
                "Describe what you want to build…"
            },
            &self.prompt_draft,
        )
        .id(Id::from("launcher-prompt"))
        .width(Length::Fill)
        .size(prompt_size)
        .padding([(9. * scale).max(5.), (17. * scale).max(5.)])
        .style(move |_, s| bare_input(&prompt_theme, s))
        .on_input(Msg::PromptChanged)
        .on_submit(Msg::CreatePrototype);
        let primary = t.clone();
        let action = row![
            text("Create").font(BOLD).size(prompt_size),
            icon(Icon::Arrow, prompt_size, t.primary_foreground)
        ]
        .spacing((12. * scale).max(5.))
        .align_y(Alignment::Center);
        let create = container(
            button(action)
                .padding([(12. * scale).max(8.), (30. * scale).max(10.)])
                .on_press(Msg::CreatePrototype)
                .style(move |_, s| {
                    let mut style = primary.button_primary_style(s);
                    style.border.radius = (12. * scale).max(7.).into();
                    style
                }),
        )
        .id(Id::from("launcher-create"));
        let mut prompt = row![input, create].align_y(Alignment::Center).spacing(8);
        if self.trial_in_flight {
            prompt = prompt.push(action_button(
                t,
                "launcher-trial-cancel",
                "Cancel",
                Msg::CancelTrial,
                false,
            ));
        }
        let card = t.clone();
        let prompt = container(prompt)
            .padding((11. * scale).max(6.))
            .width(Length::Fill)
            .style(move |_| {
                let mut panel = card.surface_card();
                panel.background = Some(mix(card.card, card.secondary, 0.42).into());
                panel.border = Border {
                    radius: (18. * scale).max(11.).into(),
                    width: 1.4,
                    color: mix(card.border, card.primary, 0.12),
                };
                panel
            });
        let mut hero = column![
            text("What would you like to build?")
                .size((52. * scale).max(18.))
                .font(BOLD)
                .align_x(Alignment::Center),
            Space::new().height((52. * scale).max(16.)),
            kinds,
            Space::new().height((48. * scale).max(14.)),
            prompt,
        ]
        .width(width)
        .align_x(Alignment::Center);
        if self.trial_in_flight && !self.trial_stage.is_empty() {
            hero = hero.push(
                container(text(&self.trial_stage).size(14).color(t.muted_foreground)).padding(12),
            );
        }
        if let Some(trial) = &self.trial {
            let panel = t.clone();
            let contents = column![
                text(&trial.title).size(20).font(BOLD),
                text(if trial.interactions > 0 {
                    "Preview tested. Open your project to keep working."
                } else {
                    "Try the preview before saving a project."
                })
                .size(14)
                .color(t.muted_foreground),
                row![
                    action_button(
                        t,
                        "launcher-trial-interact",
                        "Try preview",
                        Msg::TrialInteract,
                        false
                    ),
                    action_button(
                        t,
                        "launcher-trial-accept",
                        "Open project",
                        Msg::TrialAccept,
                        true
                    ),
                    action_button(
                        t,
                        "launcher-trial-discard",
                        "Discard",
                        Msg::TrialDiscard,
                        false
                    ),
                ]
                .spacing(8)
                .wrap()
            ]
            .spacing(10);
            hero = hero.push(Space::new().height(18)).push(
                container(contents)
                    .id(Id::from("launcher-trial-card"))
                    .padding(if narrow { 12 } else { 20 })
                    .width(Length::Fill)
                    .style(move |_| panel.surface_card()),
            );
        } else if !self.recent_entries.is_empty() && !self.trial_in_flight {
            let mut links = row![text("Recent").size(13).color(t.muted_foreground)]
                .spacing(8)
                .align_y(Alignment::Center);
            for (idx, entry) in self.recent_entries.iter().take(3).enumerate() {
                let theme = t.clone();
                let title = clipped(&entry.title, 18);
                links = links.push(
                    container(
                        button(text(title).size(13))
                            .padding([6, 10])
                            .on_press(Msg::OpenRecent(idx))
                            .style(move |_, s| ghost(&theme, s)),
                    )
                    .id(Id::from(format!("recent-{idx}"))),
                );
            }
            hero = hero.push(Space::new().height(12)).push(links.wrap());
        }
        if !self.status_message.is_empty() && (!self.trial_in_flight || self.trial_stage.is_empty())
        {
            let message = self.status_message.to_ascii_lowercase();
            let error = ["failed", "error", "authentication", "timeout"]
                .iter()
                .any(|s| message.contains(s));
            if error && self.trial.is_none() && !message.starts_with("failed opening") {
                let card = t.clone();
                let details = column![
                    text(&self.status_message).size(14).color(t.error),
                    row![
                        action_button(
                            t,
                            "launcher-error-retry",
                            "Retry",
                            Msg::CreatePrototype,
                            true
                        ),
                        action_button(
                            t,
                            "launcher-error-settings",
                            "Open Settings",
                            Msg::ToggleSettings,
                            false
                        ),
                    ]
                    .spacing(8)
                ]
                .spacing(10);
                hero = hero.push(Space::new().height(12)).push(
                    container(details)
                        .id(Id::from("launcher-error-guidance"))
                        .padding(14)
                        .width(Length::Fill)
                        .style(move |_| card.surface_muted_banner(card.error)),
                );
            } else if self.trial.is_none() || error {
                hero = hero.push(
                    container(text(&self.status_message).size(13).color(if error {
                        t.error
                    } else {
                        t.muted_foreground
                    }))
                    .padding(10),
                );
            }
        }
        hero.into()
    }
}

pub(super) fn clipped(title: &str, max: usize) -> String {
    let mut chars = title.chars();
    let mut result: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        result.push('…');
    }
    result
}

fn action_button(
    t: &Tokens,
    id: &'static str,
    label: &'static str,
    action: Msg,
    primary: bool,
) -> Element<'static> {
    let theme = t.clone();
    container(
        button(text(label).size(14).font(SEMIBOLD))
            .padding([9, 14])
            .on_press(action)
            .style(move |_, s| {
                if primary {
                    theme.button_primary_style(s)
                } else {
                    theme.button_secondary_style(s)
                }
            }),
    )
    .id(Id::from(id))
    .into()
}
