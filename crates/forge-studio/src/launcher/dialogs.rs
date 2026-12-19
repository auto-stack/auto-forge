use super::art;
use super::screen::{bare_input, clipped, ghost, Element, BOLD, SEMIBOLD};
use super::{
    LauncherMsg as Msg, LauncherSurfaceUi, ResolvedThemeTokens as Tokens, ThemeFamily, ThemeMode,
};
use crate::icons::{icon, Icon};
use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
use iced::{Alignment, Border, Color, Length, Size};
use iced_wgpu::core::widget::Id;

fn line(t: &Tokens) -> Element<'static> {
    let color = t.border;
    container(Space::new())
        .width(Length::Fill)
        .height(1)
        .style(move |_| container::Style {
            background: Some(color.into()),
            ..Default::default()
        })
        .into()
}

fn field(
    t: &Tokens,
    symbol: Icon,
    value: &str,
    hint: &str,
    id: &'static str,
    update: fn(String) -> Msg,
) -> Element<'static> {
    let theme = t.clone();
    let mut input = text_input(hint, value)
        .id(Id::from(id))
        .width(Length::Fill)
        .size(15)
        .padding([9, 0])
        .on_input(update)
        .style(move |_, s| bare_input(&theme, s));
    if id == "launcher-open-path" {
        input = input.on_submit(Msg::OpenProjectPath);
    }
    let color = t.foreground;
    let style = t.text_input_style(text_input::Status::Active);
    container(
        row![icon(symbol, 19., color), input]
            .align_y(Alignment::Center)
            .spacing(10),
    )
    .padding([1, 12])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(style.background),
        border: style.border,
        ..Default::default()
    })
    .into()
}

fn action(
    t: &Tokens,
    label: &'static str,
    id: &'static str,
    press: Msg,
    primary: bool,
) -> Element<'static> {
    let theme = t.clone();
    container(
        button(
            text(label)
                .size(17)
                .font(BOLD)
                .width(Length::Fill)
                .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .on_press(press)
        .padding([11, 8])
        .style(move |_, s| {
            if primary {
                theme.button_primary_style(s)
            } else {
                theme.button_secondary_style(s)
            }
        }),
    )
    .width(Length::Fill)
    .id(Id::from(id))
    .into()
}

impl LauncherSurfaceUi {
    pub(super) fn dialog(&self, t: &Tokens, size: Size) -> Element<'_> {
        let compact = size.width < 510.;
        let short = size.height < 590.;
        let (name, symbol, id, close) = if self.show_settings {
            (
                "Settings",
                Icon::Settings,
                "launcher-settings-modal",
                "launcher-settings-close",
            )
        } else {
            (
                "Projects",
                Icon::Folder,
                "launcher-projects-modal",
                "launcher-projects-close",
            )
        };
        let theme = t.clone();
        let header = row![
            icon(symbol, 28., t.foreground),
            text(name).size(26).font(BOLD),
            Space::new().width(Length::Fill),
            container(
                button(icon(Icon::Close, 21., t.foreground))
                    .padding(6)
                    .on_press(Msg::CloseModals)
                    .style(move |_, s| ghost(&theme, s))
            )
            .id(Id::from(close))
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        let content = if self.show_settings {
            self.settings(t, compact, short)
        } else {
            self.projects(t, compact)
        };
        let panel = t.clone();
        let margin = if compact || short { 14. } else { 24. };
        let gap = if short { 13. } else { 20. };
        let modal =
            container(column![header, scrollable(content).width(Length::Fill)].spacing(gap))
                .id(Id::from(id))
                .padding(margin)
                .width(if self.show_settings { 508. } else { 474. })
                .max_height((size.height - 2. * margin).max(100.))
                .style(move |_| {
                    let mut style = panel.surface_popover();
                    style.border.radius = 18.0.into();
                    style
                });
        container(modal).padding(margin).center(Length::Fill).into()
    }

    fn projects(&self, t: &Tokens, compact: bool) -> Element<'_> {
        let mut recent = column![].spacing(4);
        if self.recent_entries.is_empty() {
            recent = recent.push(
                container(
                    text("No recent projects yet.")
                        .size(15)
                        .color(t.muted_foreground),
                )
                .padding([14, 0]),
            );
        }
        for (idx, entry) in self.recent_entries.iter().take(6).enumerate() {
            let theme = t.clone();
            let name = clipped(&entry.title, if compact { 22 } else { 38 });
            let summary = format!(
                "{}  ·  r{}  ·  {}",
                entry.kind.as_str(),
                entry.revision_seq,
                entry.root.display()
            );
            let row = row![
                icon(Icon::Folder, 22., t.foreground),
                column![
                    text(name).font(SEMIBOLD).size(16),
                    text(summary).size(12).color(t.muted_foreground)
                ]
                .spacing(3)
                .width(Length::Fill),
                icon(Icon::Arrow, 17., t.muted_foreground)
            ]
            .spacing(13)
            .align_y(Alignment::Center);
            recent = recent.push(
                container(
                    button(row)
                        .width(Length::Fill)
                        .padding([10, 6])
                        .on_press(Msg::OpenRecent(idx))
                        .style(move |_, s| ghost(&theme, s)),
                )
                .id(Id::from(format!("recent-{idx}")))
                .width(Length::Fill),
            );
        }
        let mut controls = column![
            text("Open project").size(18).font(SEMIBOLD),
            field(
                t,
                Icon::Folder,
                &self.open_project_path,
                "Project folder path",
                "launcher-open-path",
                Msg::OpenPathChanged
            ),
            row![
                action(
                    t,
                    "Browse",
                    "launcher-browse-btn",
                    Msg::BrowseOpenPath,
                    false
                ),
                action(t, "Open", "launcher-open-btn", Msg::OpenProjectPath, true)
            ]
            .spacing(12),
        ]
        .spacing(15)
        .width(Length::Fill);
        if self.status_message.starts_with("Failed opening") {
            controls = controls.push(text(&self.status_message).size(14).color(t.error));
        }
        controls
            .push(Space::new().height(3))
            .push(line(t))
            .push(text("Recent").size(18).font(SEMIBOLD))
            .push(
                container(recent)
                    .id(Id::from("launcher-recents"))
                    .width(Length::Fill),
            )
            .into()
    }

    fn settings(&self, t: &Tokens, compact: bool, short: bool) -> Element<'_> {
        let mut families = row![].spacing(4);
        for (name, label) in [
            ("stella", "Stella"),
            ("Auto", "Auto"),
            ("Solarized", "Solarized"),
            ("scaffold", "Scaffold"),
            ("zinc", "Zinc"),
        ] {
            let theme = t.clone();
            let selected =
                ThemeFamily::from_name(&self.theme_family) == ThemeFamily::from_name(name);
            let ink = if selected {
                t.primary
            } else {
                t.muted_foreground
            };
            let tab = button(text(label).size(14).font(SEMIBOLD).color(ink))
                .padding([7, if compact { 6 } else { 12 }])
                .on_press(Msg::SelectThemeFamily(name.into()))
                .style(move |_, s| ghost(&theme, s));
            let underline = container(Space::new())
                .width(if compact { 38 } else { 58 })
                .height(2)
                .style(move |_| container::Style {
                    background: selected.then_some(ink.into()),
                    ..Default::default()
                });
            families = families.push(
                container(column![tab, underline].align_x(Alignment::Center)).id(Id::from(
                    format!("launcher-theme-family-{}", name.to_ascii_lowercase()),
                )),
            );
        }
        let mut modes = row![].spacing(5);
        for (name, label, symbol) in [
            ("dark", "Dark", Icon::Moon),
            ("light", "Light", Icon::Sun),
            ("system", "System", Icon::Monitor),
        ] {
            let theme = t.clone();
            let selected = ThemeMode::from_name(&self.theme_mode) == ThemeMode::from_name(name);
            let mut content = row![].spacing(8).align_y(Alignment::Center);
            if !compact {
                content = content.push(icon(
                    symbol,
                    19.,
                    if selected {
                        t.primary_foreground
                    } else {
                        t.foreground
                    },
                ));
            }
            content = content.push(text(label).size(15).font(SEMIBOLD));
            modes = modes.push(
                container(
                    button(container(content).center_x(Length::Fill))
                        .width(Length::Fill)
                        .padding([10, 4])
                        .on_press(Msg::SelectThemeMode(name.into()))
                        .style(move |_, s| theme.button_tab_style(selected, s)),
                )
                .width(Length::Fill)
                .id(Id::from(format!("launcher-theme-mode-{name}"))),
            );
        }
        let labeled = |label: &'static str, input: Element<'static>| {
            row![
                text(label).size(15).width(if compact { 68 } else { 92 }),
                input
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        };
        let enabled = self.prefer_remote_provider;
        let track = if enabled { t.primary } else { t.border };
        let switch = container(art::Icon::Dot.draw(21., Color::WHITE))
            .width(44)
            .padding(3)
            .align_x(if enabled {
                Alignment::End
            } else {
                Alignment::Start
            })
            .style(move |_| container::Style {
                background: Some(track.into()),
                border: Border {
                    radius: 16.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            });
        let theme = t.clone();
        let toggle = container(
            button(
                row![
                    icon(Icon::Layers, 21., t.foreground),
                    text("Prefer Remote AI").size(16),
                    Space::new().width(Length::Fill),
                    switch
                ]
                .align_y(Alignment::Center)
                .spacing(10),
            )
            .width(Length::Fill)
            .padding([3, 2])
            .on_press(Msg::TogglePreferRemote)
            .style(move |_, s| ghost(&theme, s)),
        )
        .width(Length::Fill)
        .id(Id::from("settings-prefer-remote"));
        column![
            families.wrap(),
            modes,
            line(t),
            labeled(
                "Folder",
                field(
                    t,
                    Icon::Folder,
                    &self.project_name,
                    "Auto-generated from prompt",
                    "launcher-project-name",
                    Msg::ProjectNameChanged
                )
            ),
            labeled(
                "Model",
                field(
                    t,
                    Icon::Layers,
                    &self.model,
                    "Model ID",
                    "settings-model",
                    Msg::ModelChanged
                )
            ),
            labeled(
                "Base URL",
                field(
                    t,
                    Icon::Link,
                    &self.base_url,
                    "https://…",
                    "settings-base-url",
                    Msg::BaseUrlChanged
                )
            ),
            labeled(
                "Key env",
                field(
                    t,
                    Icon::Code,
                    &self.api_key_env,
                    "AUTOFORGE_API_KEY",
                    "settings-api-key-env",
                    Msg::ApiKeyEnvChanged
                )
            ),
            line(t),
            toggle,
            action(t, "Save Settings", "settings-save", Msg::SaveSettings, true)
        ]
        .spacing(if short { 9 } else { 13 })
        .width(Length::Fill)
        .into()
    }
}
