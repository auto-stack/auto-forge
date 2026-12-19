//! Desktop Launcher UI, starter prototype agent fallback, and provider configuration panel.

use crate::settings::{detect_live_provider_available, resolve_remote_provider, LauncherSettings};
use crate::theme::{ResolvedThemeTokens, ThemeFamily, ThemeMode};
use agp::host::iced_surface::{SurfaceElement, SurfaceUi};
use forge_agent::{
    AgentError, AgentPort, CancelToken, ContextSnapshot, Proposal, ProposalFilePatch,
    ProviderReply, StreamEvent,
};
use forge_app::{
    CreationRequest, ForgeAppSession, PrototypeCoordinator, PrototypeError, PrototypeKind,
    RecentProjectEntry, RecentProjectsStore, TemplateRegistry,
};
use forge_project::FileEditKind;
use iced::widget::{button, column, container, row, scrollable, text, text_input, themer};
use iced::{Alignment, Color, Length};
use iced_wgpu::core::widget::Id;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

static NEXT_LAUNCHER_REQ_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherTrialSummary {
    pub request_id: String,
    pub kind: PrototypeKind,
    pub title: String,
    pub theme: String,
    pub prompt: String,
    pub interactions: usize,
    pub observation_summary: String,
}

#[derive(Clone, Debug)]
pub enum LauncherMsg {
    SelectKind(PrototypeKind),
    ProjectNameChanged(String),
    PromptChanged(String),
    OpenPathChanged(String),
    BrowseOpenPath,
    OpenProjectPath,
    ToggleProjects,
    ToggleSettings,
    CloseModals,
    BaseUrlChanged(String),
    ModelChanged(String),
    ApiKeyEnvChanged(String),
    TogglePreferRemote,
    SelectThemeFamily(String),
    SelectThemeMode(String),
    SaveSettings,
    CreatePrototype,
    TrialInteract,
    TrialAccept,
    TrialDiscard,
    CancelTrial,
    OpenRecent(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherCommand {
    CreatePrototype,
    BrowseOpenPath,
    OpenExistingProject(PathBuf),
    TrialInteract,
    TrialAccept,
    TrialDiscard,
    CancelTrial,
    SaveSettings,
    ThemeChanged,
    OpenRecent(usize),
}

/// Iced `SurfaceUi` rendering the zero-argument Studio Launcher & local settings drawer.
#[derive(Clone, Debug)]
pub struct LauncherSurfaceUi {
    pub selected_kind: PrototypeKind,
    pub project_name: String,
    pub prompt_draft: String,
    pub open_project_path: String,
    pub show_projects: bool,
    pub show_settings: bool,
    pub base_url: String,
    pub model: String,
    pub api_key_env: String,
    pub prefer_remote_provider: bool,
    pub remote_available: bool,
    pub theme_family: String,
    pub theme_mode: String,
    pub status_message: String,
    pub trial_in_flight: bool,
    pub trial_stage: String,
    pub trial: Option<LauncherTrialSummary>,
    pub recent_entries: Vec<RecentProjectEntry>,
    pub pending_cmd: Option<LauncherCommand>,
}

impl LauncherSurfaceUi {
    pub fn new(settings: &LauncherSettings, recents: &[RecentProjectEntry]) -> Self {
        Self {
            selected_kind: PrototypeKind::App,
            project_name: String::new(),
            prompt_draft: String::new(),
            open_project_path: String::new(),
            show_projects: false,
            show_settings: false,
            base_url: settings.base_url.clone(),
            model: settings.model.clone(),
            api_key_env: settings.api_key_env.clone(),
            prefer_remote_provider: settings.prefer_remote_provider,
            remote_available: detect_live_provider_available(settings),
            theme_family: settings.theme_family.clone(),
            theme_mode: settings.theme_mode.clone(),
            status_message: String::new(),
            trial_in_flight: false,
            trial_stage: String::new(),
            trial: None,
            recent_entries: recents.to_vec(),
            pending_cmd: None,
        }
    }

    pub fn sync_from_stores(
        &mut self,
        settings: &LauncherSettings,
        recents: &[RecentProjectEntry],
    ) {
        self.base_url = settings.base_url.clone();
        self.model = settings.model.clone();
        self.api_key_env = settings.api_key_env.clone();
        self.prefer_remote_provider = settings.prefer_remote_provider;
        self.remote_available = detect_live_provider_available(settings);
        self.theme_family = settings.theme_family.clone();
        self.theme_mode = settings.theme_mode.clone();
        self.recent_entries = recents.to_vec();
    }

    pub fn derived_display_title(&self) -> String {
        let explicit = self.project_name.trim();
        if !explicit.is_empty() {
            return explicit.to_string();
        }
        let raw = self.prompt_draft.trim();
        let cleaned = strip_leading_prompt_fillers(raw);
        let candidate =
            requested_title(cleaned)
                .unwrap_or_else(|| if cleaned.is_empty() { raw } else { cleaned });
        let clipped: String = candidate.chars().take(24).collect();
        let trimmed = clipped.trim();
        if trimmed.is_empty() {
            match self.selected_kind {
                PrototypeKind::App => "Starter App".to_string(),
                PrototypeKind::Game2D => "Starter 2D Game".to_string(),
                PrototypeKind::Game3D => "Starter 3D Game".to_string(),
            }
        } else {
            trimmed.to_string()
        }
    }

    pub fn sanitized_project_slug(&self) -> String {
        let mut slug: String = self
            .project_name
            .trim()
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if slug.trim_matches('_').is_empty() {
            let words: Vec<String> = self
                .prompt_draft
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| !w.is_empty())
                .take(4)
                .map(|w| w.to_ascii_lowercase())
                .collect();
            let non_trivial = words.iter().any(|w| {
                !matches!(w.as_str(), "app" | "2d" | "3d" | "game" | "ui") && w.len() >= 2
            });
            if non_trivial {
                slug = words.join("_").chars().take(32).collect();
            } else if !self.prompt_draft.trim().is_empty() {
                let prefix = match self.selected_kind {
                    PrototypeKind::App => "app",
                    PrototypeKind::Game2D => "game2d",
                    PrototypeKind::Game3D => "game3d",
                };
                let short_hex = short_prompt_hash(&self.prompt_draft);
                slug = format!("{prefix}_{short_hex}");
            } else {
                slug.clear();
            }
        }
        if slug.is_empty() {
            slug = match self.selected_kind {
                PrototypeKind::App => "app_starter".to_string(),
                PrototypeKind::Game2D => "game2d_starter".to_string(),
                PrototypeKind::Game3D => "game3d_starter".to_string(),
            };
        }
        slug
    }
}

fn requested_title(prompt: &str) -> Option<&str> {
    let rest = ["标题叫", "名字叫", "取名为", "名为"]
        .iter()
        .find_map(|prefix| prompt.split_once(prefix).map(|(_, v)| v))
        .or_else(|| prompt.strip_prefix('叫'))?
        .trim();
    let name = rest
        .split(['，', ',', '。', '！', '!', '\n'])
        .next()?
        .trim();
    let name = name
        .split_once('的')
        .map_or(name, |(first, _)| first)
        .trim()
        .trim_matches(['「', '」', '“', '”', '"', '《', '》']);
    (!name.is_empty()).then_some(name)
}

#[test]
fn plan046_keep_explicit_title_without_the_prompt() {
    assert_eq!(
        requested_title("叫 FocusFlow 的番茄钟待办工作台"),
        Some("FocusFlow")
    );
    assert_eq!(requested_title("整理笔记，标题叫「青山」"), Some("青山"));
    assert_eq!(requested_title("安静的桌面应用"), None);
}

fn strip_leading_prompt_fillers(s: &str) -> &str {
    const PREFIXES: &[&str] = &[
        "请帮我做一个",
        "帮我做一个",
        "请做一个",
        "做一个",
        "生成一个",
        "创建一个",
        "制作一个",
        "build a ",
        "create a ",
        "make a ",
    ];
    let trimmed = s.trim();
    let lower = trimmed.to_ascii_lowercase();
    for p in PREFIXES {
        if p.is_ascii() {
            if lower.starts_with(p) && trimmed.is_char_boundary(p.len()) {
                return trimmed[p.len()..].trim_start();
            }
        } else if let Some(rest) = trimmed.strip_prefix(p) {
            return rest.trim_start();
        }
    }
    trimmed
}

fn short_prompt_hash(prompt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prompt.trim().as_bytes());
    let digest = hasher.finalize();
    format!("{:02x}{:02x}{:02x}", digest[0], digest[1], digest[2])
}

impl SurfaceUi for LauncherSurfaceUi {
    type Message = LauncherMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let tokens = ResolvedThemeTokens::resolve(&self.theme_family, &self.theme_mode);
        let t_proj_btn = tokens.clone();
        let t_set_btn = tokens.clone();

        let projects_label = if self.recent_entries.is_empty() {
            "Projects".to_string()
        } else {
            format!("Projects ({})", self.recent_entries.len())
        };

        let ai_badge = if self.prefer_remote_provider && self.remote_available {
            format!("Live AI: {}", self.model)
        } else if self.prefer_remote_provider {
            "Offline · AI key missing".to_string()
        } else {
            "Offline".to_string()
        };

        let header = container(
            row![
                text("AutoForge").size(18).color(tokens.foreground),
                text(ai_badge).size(11).color(tokens.muted_foreground),
                container(text("")).width(Length::Fill),
                container(
                    button(text(projects_label).size(12))
                        .padding([6, 12])
                        .on_press(LauncherMsg::ToggleProjects)
                        .style(move |_, status| t_proj_btn
                            .button_tab_style(self.show_projects, status))
                )
                .id(Id::from("launcher-projects-toggle")),
                container(
                    button(text("Settings").size(12))
                        .padding([6, 12])
                        .on_press(LauncherMsg::ToggleSettings)
                        .style(
                            move |_, status| t_set_btn.button_tab_style(self.show_settings, status)
                        )
                )
                .id(Id::from("launcher-settings-toggle")),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([16, 24])
        .width(Length::Fill);

        let body: SurfaceElement<'_, Self::Message> = if self.show_projects {
            let t_close = tokens.clone();
            let t_open_in = tokens.clone();
            let t_browse = tokens.clone();
            let t_open = tokens.clone();
            let mut recents_col = column![].spacing(6);
            if self.recent_entries.is_empty() {
                recents_col = recents_col.push(
                    text("No recent projects yet.")
                        .size(12)
                        .color(tokens.muted_foreground),
                );
            } else {
                for (idx, entry) in self.recent_entries.iter().take(6).enumerate() {
                    let label = format!(
                        "{} [{}] r{} — {}",
                        entry.title,
                        entry.kind.as_str(),
                        entry.revision_seq,
                        entry.root.display()
                    );
                    let t_rec = tokens.clone();
                    recents_col = recents_col.push(
                        container(
                            button(text(label).size(12))
                                .padding([8, 12])
                                .width(Length::Fill)
                                .on_press(LauncherMsg::OpenRecent(idx))
                                .style(move |_, status| t_rec.button_secondary_style(status)),
                        )
                        .id(Id::from(format!("recent-{idx}")))
                        .width(Length::Fill),
                    );
                }
            }
            let t_modal = tokens.clone();
            let modal = container(
                column![
                    row![
                        text("Open & Recent Projects").size(16),
                        container(text("")).width(Length::Fill),
                        container(
                            button(text("Close").size(12))
                                .padding([5, 10])
                                .on_press(LauncherMsg::CloseModals)
                                .style(move |_, status| t_close.button_secondary_style(status)),
                        )
                        .id(Id::from("launcher-projects-close")),
                    ]
                    .align_y(Alignment::Center),
                    text("Open Existing Project Folder")
                        .size(12)
                        .color(tokens.muted_foreground),
                    row![
                        container(
                            text_input(
                                "Path to existing project folder...",
                                &self.open_project_path
                            )
                            .on_input(LauncherMsg::OpenPathChanged)
                            .on_submit(LauncherMsg::OpenProjectPath)
                            .style(move |_, status| t_open_in.text_input_style(status))
                            .padding(8),
                        )
                        .id(Id::from("launcher-open-path"))
                        .width(Length::Fill),
                        container(
                            button(text("Browse...").size(12))
                                .padding([8, 12])
                                .on_press(LauncherMsg::BrowseOpenPath)
                                .style(move |_, status| t_browse.button_secondary_style(status)),
                        )
                        .id(Id::from("launcher-browse-btn")),
                        container(
                            button(text("Open").size(12))
                                .padding([8, 14])
                                .on_press(LauncherMsg::OpenProjectPath)
                                .style(move |_, status| t_open.button_primary_style(status)),
                        )
                        .id(Id::from("launcher-open-btn")),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text("Recent Projects")
                        .size(12)
                        .color(tokens.muted_foreground),
                    container(scrollable(recents_col))
                        .id(Id::from("launcher-recents"))
                        .max_height(260.0)
                        .width(Length::Fill),
                ]
                .spacing(12),
            )
            .id(Id::from("launcher-projects-modal"))
            .padding(20)
            .width(Length::Fixed(640.0))
            .style(move |_| t_modal.surface_popover());

            container(modal)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Center)
                .into()
        } else if self.show_settings {
            let active_family = ThemeFamily::from_name(&self.theme_family);
            let active_mode = ThemeMode::from_name(&self.theme_mode);
            let fam_btn = |fam_id: &'static str, label: &'static str| {
                let is_act = active_family == ThemeFamily::from_name(fam_id);
                let tf = tokens.clone();
                container(
                    button(text(label).size(12))
                        .padding([5, 10])
                        .on_press(LauncherMsg::SelectThemeFamily(fam_id.to_string()))
                        .style(move |_, status| tf.button_tab_style(is_act, status)),
                )
                .id(Id::from(format!(
                    "launcher-theme-family-{}",
                    fam_id.to_ascii_lowercase()
                )))
            };
            let mode_btn = |m_id: &'static str, label: &'static str| {
                let is_act = active_mode == ThemeMode::from_name(m_id);
                let tm = tokens.clone();
                container(
                    button(text(label).size(12))
                        .padding([5, 10])
                        .on_press(LauncherMsg::SelectThemeMode(m_id.to_string()))
                        .style(move |_, status| tm.button_tab_style(is_act, status)),
                )
                .id(Id::from(format!("launcher-theme-mode-{m_id}")))
            };
            let t_close = tokens.clone();
            let t_name = tokens.clone();
            let t_s1 = tokens.clone();
            let t_s2 = tokens.clone();
            let t_s3 = tokens.clone();
            let t_save = tokens.clone();
            let t_panel = tokens.clone();
            let modal = container(
                column![
                    row![
                        text("Settings").size(16),
                        container(text("")).width(Length::Fill),
                        container(
                            button(text("Close").size(12))
                                .padding([5, 10])
                                .on_press(LauncherMsg::CloseModals)
                                .style(move |_, status| t_close.button_secondary_style(status)),
                        )
                        .id(Id::from("launcher-settings-close")),
                    ]
                    .align_y(Alignment::Center),
                    text("Appearance").size(13).color(tokens.muted_foreground),
                    row![
                        text("Theme")
                            .size(12)
                            .color(tokens.muted_foreground)
                            .width(96),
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
                            .width(96),
                        mode_btn("dark", "Dark"),
                        mode_btn("light", "Light"),
                        mode_btn("system", "System"),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text("Project & Model Provider")
                        .size(13)
                        .color(tokens.muted_foreground),
                    row![
                        text("Folder Name")
                            .size(12)
                            .color(tokens.muted_foreground)
                            .width(96),
                        container(
                            text_input("Auto-generated from prompt if empty", &self.project_name)
                                .on_input(LauncherMsg::ProjectNameChanged)
                                .style(move |_, status| t_name.text_input_style(status))
                                .padding(6),
                        )
                        .id(Id::from("launcher-project-name"))
                        .width(Length::Fill),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    row![
                        text("Base URL")
                            .size(12)
                            .color(tokens.muted_foreground)
                            .width(96),
                        container(
                            text_input("https://...", &self.base_url)
                                .on_input(LauncherMsg::BaseUrlChanged)
                                .style(move |_, status| t_s1.text_input_style(status))
                                .padding(6),
                        )
                        .id(Id::from("settings-base-url"))
                        .width(Length::Fill),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    row![
                        text("Model")
                            .size(12)
                            .color(tokens.muted_foreground)
                            .width(96),
                        container(
                            text_input("model id", &self.model)
                                .on_input(LauncherMsg::ModelChanged)
                                .style(move |_, status| t_s2.text_input_style(status))
                                .padding(6),
                        )
                        .id(Id::from("settings-model"))
                        .width(Length::Fill),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    row![
                        text("API Key Env")
                            .size(12)
                            .color(tokens.muted_foreground)
                            .width(96),
                        container(
                            text_input("AUTOFORGE_API_KEY", &self.api_key_env)
                                .on_input(LauncherMsg::ApiKeyEnvChanged)
                                .style(move |_, status| t_s3.text_input_style(status))
                                .padding(6),
                        )
                        .id(Id::from("settings-api-key-env"))
                        .width(Length::Fill),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    {
                        let t_pref = tokens.clone();
                        let active = self.prefer_remote_provider;
                        let label = if active {
                            if self.remote_available {
                                "Prefer Remote AI: ON (Live Ready)"
                            } else {
                                "Prefer Remote AI: ON (No Key Found)"
                            }
                        } else {
                            "Prefer Remote AI: OFF (Offline Starter)"
                        };
                        row![
                                text("AI Provider")
                                    .size(12)
                                    .color(tokens.muted_foreground)
                                    .width(96),
                                container(
                                    button(text(label).size(12))
                                        .padding([6, 12])
                                        .on_press(LauncherMsg::TogglePreferRemote)
                                        .style(move |_, status| t_pref
                                            .button_tab_style(active, status)),
                                )
                                .id(Id::from("settings-prefer-remote")),
                            ]
                        .spacing(8)
                        .align_y(Alignment::Center)
                    },
                    row![
                        container(
                            button(text("Save Settings").size(12))
                                .padding([7, 14])
                                .on_press(LauncherMsg::SaveSettings)
                                .style(move |_, status| t_save.button_primary_style(status)),
                        )
                        .id(Id::from("settings-save")),
                        text("(env var value stays outside project files)")
                            .size(11)
                            .color(tokens.muted_foreground),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                ]
                .spacing(10),
            )
            .id(Id::from("launcher-settings-modal"))
            .padding(20)
            .width(Length::Fixed(620.0))
            .style(move |_| t_panel.surface_popover());

            container(modal)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Center)
                .into()
        } else {
            let t_kind = tokens.clone();
            let kind_btn = |kind: PrototypeKind, label: &'static str, id_name: &'static str| {
                let active = self.selected_kind == kind;
                let tk = t_kind.clone();
                container(
                    button(text(label).size(14))
                        .padding([9, 20])
                        .on_press(LauncherMsg::SelectKind(kind))
                        .style(move |_, status| tk.button_tab_style(active, status)),
                )
                .id(Id::from(id_name))
            };

            let kind_row = row![
                kind_btn(PrototypeKind::App, "App", "kind-app"),
                kind_btn(PrototypeKind::Game2D, "2D Game", "kind-game2d"),
                kind_btn(PrototypeKind::Game3D, "3D Game", "kind-game3d"),
            ]
            .spacing(12)
            .align_y(Alignment::Center);

            let t_prompt = tokens.clone();
            let t_create = tokens.clone();
            let mut prompt_row = row![
                container(
                    text_input("Describe what you want to build...", &self.prompt_draft)
                        .on_input(LauncherMsg::PromptChanged)
                        .on_submit(LauncherMsg::CreatePrototype)
                        .style(move |_, status| t_prompt.text_input_style(status))
                        .padding(10)
                        .size(14),
                )
                .id(Id::from("launcher-prompt"))
                .width(Length::Fill),
                container(
                    button(text("Create").size(14))
                        .padding([10, 22])
                        .on_press(LauncherMsg::CreatePrototype)
                        .style(move |_, status| t_create.button_primary_style(status)),
                )
                .id(Id::from("launcher-create")),
            ]
            .spacing(10)
            .align_y(Alignment::Center);

            if self.trial_in_flight {
                let t_cancel = tokens.clone();
                prompt_row = prompt_row.push(
                    container(
                        button(text("Cancel").size(13))
                            .padding([10, 14])
                            .on_press(LauncherMsg::CancelTrial)
                            .style(move |_, status| t_cancel.button_destructive_style(status)),
                    )
                    .id(Id::from("launcher-trial-cancel")),
                );
            }

            let t_card = tokens.clone();
            let prompt_card = container(prompt_row)
                .padding(10)
                .width(Length::Fill)
                .style(move |_| t_card.surface_card());

            let mut hero = column![
                text("What would you like to build?")
                    .size(28)
                    .color(tokens.foreground),
                kind_row,
                prompt_card,
            ]
            .spacing(18)
            .width(Length::Fixed(640.0))
            .align_x(iced::alignment::Horizontal::Center);

            if self.trial_in_flight && !self.trial_stage.is_empty() {
                hero = hero.push(
                    text(format!("Staging: {}", self.trial_stage))
                        .size(12)
                        .color(tokens.info),
                );
            }

            if let Some(trial) = &self.trial {
                let t_tri1 = tokens.clone();
                let t_tri2 = tokens.clone();
                let t_tri3 = tokens.clone();
                let t_tri_card = tokens.clone();
                let trial_card = container(
                    column![
                        text(&trial.title).size(18),
                        text(if trial.interactions > 0 {
                            "Preview tested. Open your project to keep working."
                        } else {
                            "Try the preview before saving a project."
                        })
                        .size(13)
                        .color(tokens.muted_foreground),
                        row![
                            container(
                                button(text("Try preview").size(13))
                                    .padding([6, 12])
                                    .on_press(LauncherMsg::TrialInteract)
                                    .style(move |_, status| t_tri1.button_secondary_style(status))
                            )
                            .id(Id::from("launcher-trial-interact")),
                            container(
                                button(text("Open project").size(13))
                                    .padding([6, 14])
                                    .on_press(LauncherMsg::TrialAccept)
                                    .style(move |_, status| t_tri2.button_primary_style(status))
                            )
                            .id(Id::from("launcher-trial-accept")),
                            container(
                                button(text("Discard").size(12))
                                    .padding([6, 12])
                                    .on_press(LauncherMsg::TrialDiscard)
                                    .style(move |_, status| t_tri3.button_secondary_style(status))
                            )
                            .id(Id::from("launcher-trial-discard")),
                        ]
                        .spacing(8),
                    ]
                    .spacing(8),
                )
                .id(Id::from("launcher-trial-card"))
                .padding(14)
                .width(Length::Fill)
                .style(move |_| t_tri_card.surface_card());
                hero = hero.push(trial_card);
            } else if !self.recent_entries.is_empty() {
                let mut chips = row![text("Recent:").size(12).color(tokens.muted_foreground)]
                    .spacing(8)
                    .align_y(Alignment::Center);
                for (idx, entry) in self.recent_entries.iter().take(3).enumerate() {
                    let t_chip = tokens.clone();
                    chips = chips.push(
                        container(
                            button(text(&entry.title).size(12))
                                .padding([5, 10])
                                .on_press(LauncherMsg::OpenRecent(idx))
                                .style(move |_, status| t_chip.button_secondary_style(status)),
                        )
                        .id(Id::from(format!("recent-{idx}"))),
                    );
                }
                hero = hero.push(chips);
            }

            if !self.status_message.is_empty() {
                let lower = self.status_message.to_ascii_lowercase();
                let is_err = lower.contains("failed")
                    || lower.contains("error")
                    || lower.contains("authentication")
                    || lower.contains("timeout");
                if is_err && self.trial.is_none() {
                    let t_err_card = tokens.clone();
                    let t_retry = tokens.clone();
                    let t_set = tokens.clone();
                    let err_card =
                        container(
                            column![
                                text(&self.status_message).size(12).color(tokens.error),
                                row![
                                    container(
                                        button(text("Retry").size(12))
                                            .padding([5, 12])
                                            .on_press(LauncherMsg::CreatePrototype)
                                            .style(move |_, status| t_retry
                                                .button_primary_style(status)),
                                    )
                                    .id(Id::from("launcher-error-retry")),
                                    container(
                                        button(text("Open Settings").size(12))
                                            .padding([5, 12])
                                            .on_press(LauncherMsg::ToggleSettings)
                                            .style(move |_, status| t_set
                                                .button_secondary_style(status)),
                                    )
                                    .id(Id::from("launcher-error-settings")),
                                ]
                                .spacing(8),
                            ]
                            .spacing(8),
                        )
                        .id(Id::from("launcher-error-guidance"))
                        .padding(12)
                        .width(Length::Fill)
                        .style(move |_| t_err_card.surface_muted_banner(t_err_card.error));
                    hero = hero.push(err_card);
                } else if self.trial.is_none() || is_err {
                    hero = hero.push(text(&self.status_message).size(12).color(if is_err {
                        tokens.error
                    } else {
                        tokens.muted_foreground
                    }));
                }
            }

            container(hero)
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Center)
                .into()
        };

        let t_root = tokens.clone();
        let root: SurfaceElement<'_, Self::Message> = container(
            column![header, body]
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            text_color: Some(t_root.foreground),
            ..Default::default()
        })
        .into();

        themer(Some(tokens.iced_theme()), root).into()
    }

    fn update(&mut self, message: Self::Message) {
        match message {
            LauncherMsg::SelectKind(kind) => self.selected_kind = kind,
            LauncherMsg::ProjectNameChanged(v) => self.project_name = v,
            LauncherMsg::PromptChanged(v) => self.prompt_draft = v,
            LauncherMsg::OpenPathChanged(v) => self.open_project_path = v,
            LauncherMsg::BrowseOpenPath => {
                self.pending_cmd = Some(LauncherCommand::BrowseOpenPath);
            }
            LauncherMsg::OpenProjectPath => {
                self.pending_cmd = Some(LauncherCommand::OpenExistingProject(PathBuf::from(
                    self.open_project_path.trim(),
                )));
            }
            LauncherMsg::ToggleProjects => {
                self.show_projects = !self.show_projects;
                if self.show_projects {
                    self.show_settings = false;
                }
            }
            LauncherMsg::ToggleSettings => {
                self.show_settings = !self.show_settings;
                if self.show_settings {
                    self.show_projects = false;
                }
            }
            LauncherMsg::CloseModals => {
                self.show_projects = false;
                self.show_settings = false;
            }
            LauncherMsg::BaseUrlChanged(v) => self.base_url = v,
            LauncherMsg::ModelChanged(v) => self.model = v,
            LauncherMsg::ApiKeyEnvChanged(v) => self.api_key_env = v,
            LauncherMsg::TogglePreferRemote => {
                self.prefer_remote_provider = !self.prefer_remote_provider;
            }
            LauncherMsg::SelectThemeFamily(fam) => {
                self.theme_family = ThemeFamily::from_name(&fam).as_str().to_string();
                self.pending_cmd = Some(LauncherCommand::ThemeChanged);
            }
            LauncherMsg::SelectThemeMode(mode) => {
                self.theme_mode = ThemeMode::from_name(&mode).as_str().to_string();
                self.pending_cmd = Some(LauncherCommand::ThemeChanged);
            }
            LauncherMsg::SaveSettings => {
                self.show_settings = false;
                self.pending_cmd = Some(LauncherCommand::SaveSettings);
            }
            LauncherMsg::CreatePrototype => {
                self.pending_cmd = Some(LauncherCommand::CreatePrototype);
            }
            LauncherMsg::TrialInteract => {
                self.pending_cmd = Some(LauncherCommand::TrialInteract);
            }
            LauncherMsg::TrialAccept => {
                self.pending_cmd = Some(LauncherCommand::TrialAccept);
            }
            LauncherMsg::TrialDiscard => {
                self.pending_cmd = Some(LauncherCommand::TrialDiscard);
            }
            LauncherMsg::CancelTrial => {
                self.pending_cmd = Some(LauncherCommand::CancelTrial);
            }
            LauncherMsg::OpenRecent(idx) => {
                self.pending_cmd = Some(LauncherCommand::OpenRecent(idx));
            }
        }
    }

    fn background(&self) -> Color {
        ResolvedThemeTokens::resolve(&self.theme_family, &self.theme_mode).background
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// Deterministic offline prototype customizer used when no remote API key is configured.
pub struct StarterTemplateAgent {
    pub title: String,
    pub theme: String,
    pub prompt: String,
    pub kind: PrototypeKind,
}

impl StarterTemplateAgent {
    pub fn from_prompt(kind: PrototypeKind, project_name: &str, prompt: &str) -> Self {
        let lower = prompt.to_ascii_lowercase();
        let theme = if lower.contains("amber")
            || lower.contains("sunset")
            || lower.contains("gold")
            || prompt.contains("火把")
            || prompt.contains("地牢")
        {
            "amber"
        } else if lower.contains("forest")
            || lower.contains("green")
            || lower.contains("village")
            || prompt.contains("森林")
            || prompt.contains("村庄")
        {
            "green"
        } else if lower.contains("crimson") || lower.contains("red") || prompt.contains("红") {
            "red"
        } else if lower.contains("purple") || lower.contains("violet") || prompt.contains("紫") {
            "purple"
        } else {
            "ocean"
        };
        let cleaned_name = project_name.trim();
        let fallback_title = match kind {
            PrototypeKind::App => "Starter App",
            PrototypeKind::Game2D => "Starter 2D Game",
            PrototypeKind::Game3D => "Starter 3D Game",
        };
        let title = if cleaned_name.is_empty() {
            fallback_title.to_string()
        } else {
            cleaned_name.to_string()
        };
        Self {
            title,
            theme: theme.to_string(),
            prompt: prompt.to_string(),
            kind,
        }
    }
}

impl AgentPort for StarterTemplateAgent {
    fn name(&self) -> &str {
        "offline-starter-agent"
    }

    fn propose(
        &self,
        job_id: &str,
        ctx: &ContextSnapshot,
        _user_prompt: &str,
        _cancel: &CancelToken,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderReply, AgentError> {
        let rel = if ctx.authorized_files.contains_key("src/main.at") {
            "src/main.at"
        } else {
            "src/front/app.at"
        };
        let orig = ctx.authorized_files.get(rel).cloned().ok_or_else(|| {
            AgentError::ProviderError(format!("missing `{rel}` in template snapshot"))
        })?;
        let lower = self.prompt.to_ascii_lowercase();
        let autoui_directive = if lower.contains("light") || self.prompt.contains("浅色") {
            "// @theme Auto light"
        } else if lower.contains("stella") {
            "// @theme stella dark"
        } else {
            "// @theme Solarized dark"
        };

        let mut patched = orig
            .replace("Untitled App", &self.title)
            .replace("Untitled 2D Game", &self.title)
            .replace("Untitled 3D Game", &self.title)
            .replace("neutral", &self.theme)
            .replace("warm-village", &self.theme)
            .replace("sunlit-island", &self.theme)
            .replace("App prototype ready", &format!("{} ready", self.title));
        if patched.contains("// @theme Solarized dark")
            && autoui_directive != "// @theme Solarized dark"
        {
            patched = patched.replace("// @theme Solarized dark", autoui_directive);
        }

        // Customize 3D lighting tint when targeting a `view-3d` starter scene.
        let desired_3d_atmo = if lower.contains("night")
            || lower.contains("moon")
            || lower.contains("star")
            || self.prompt.contains("夜")
            || self.prompt.contains("星")
            || self.prompt.contains("月")
        {
            forge_runtime::Atmosphere3dPreset::Night
        } else if lower.contains("day")
            || lower.contains("sunlit")
            || lower.contains("sunny")
            || self.prompt.contains("白")
            || self.prompt.contains("晴")
            || self.prompt.contains("岛")
        {
            forge_runtime::Atmosphere3dPreset::Day
        } else {
            forge_runtime::Atmosphere3dPreset::Dusk
        };
        if orig.contains("view-3d") {
            match desired_3d_atmo {
                forge_runtime::Atmosphere3dPreset::Night => {
                    patched = patched
                        .replace("color: (1.0, 0.80, 0.54)", "color: (0.52, 0.68, 1.0)")
                        .replace("energy: 1.9", "energy: 0.9");
                }
                forge_runtime::Atmosphere3dPreset::Day => {
                    patched = patched
                        .replace("color: (1.0, 0.80, 0.54)", "color: (1.0, 0.96, 0.88)")
                        .replace("energy: 1.9", "energy: 2.3");
                }
                forge_runtime::Atmosphere3dPreset::Dusk => {
                    patched =
                        patched.replace("color: (1.0, 0.80, 0.54)", "color: (1.0, 0.72, 0.42)");
                }
            }
        }

        let mut edits = vec![ProposalFilePatch {
            rel_path: rel.to_string(),
            kind: FileEditKind::Modify,
            new_content: patched,
        }];

        // Customize seeded AppDataStore tasks for App workbench template.
        if orig.contains("tabs {") && ctx.authorized_files.contains_key("app_data.json") {
            let mut store = forge_runtime::AppDataStore::default();
            let seeded: Vec<forge_runtime::AppListItem> = if lower.contains("pomodoro")
                || lower.contains("focus")
                || self.prompt.contains("番茄")
                || self.prompt.contains("专注")
            {
                vec![
                    forge_runtime::AppListItem {
                        id: "1".into(),
                        title: "25分钟深度专注".into(),
                        done: false,
                        tag: "Focus".into(),
                    },
                    forge_runtime::AppListItem {
                        id: "2".into(),
                        title: "梳理今日待办事项".into(),
                        done: true,
                        tag: "Plan".into(),
                    },
                ]
            } else if lower.contains("expense")
                || lower.contains("budget")
                || self.prompt.contains("记账")
                || self.prompt.contains("预算")
            {
                vec![
                    forge_runtime::AppListItem {
                        id: "1".into(),
                        title: "核对本周日常开销".into(),
                        done: false,
                        tag: "Budget".into(),
                    },
                    forge_runtime::AppListItem {
                        id: "2".into(),
                        title: "分类餐饮与交通账目".into(),
                        done: false,
                        tag: "Cost".into(),
                    },
                ]
            } else {
                vec![
                    forge_runtime::AppListItem {
                        id: "1".into(),
                        title: format!("{} · 初始任务", self.title),
                        done: false,
                        tag: "App".into(),
                    },
                    forge_runtime::AppListItem {
                        id: "2".into(),
                        title: "在 Studio 微调界面并导出".into(),
                        done: true,
                        tag: "Ready".into(),
                    },
                ]
            };
            store.lists.insert("todos".into(), seeded);
            if let Ok(json_text) = serde_json::to_string_pretty(&store) {
                edits.push(ProposalFilePatch {
                    rel_path: forge_runtime::DEFAULT_APP_DATA_REL.into(),
                    kind: FileEditKind::Modify,
                    new_content: json_text,
                });
            }
        }

        // Customize 2D FX / Lighting mood for Scene2D adventure starter.
        if orig.contains("view-2d")
            && ctx
                .authorized_files
                .contains_key(forge_runtime::DEFAULT_FX_DOC_REL)
        {
            let mut fx = forge_runtime::ForgeFxLightingDoc::default();
            if lower.contains("rain") || self.prompt.contains("雨") {
                fx.preset = forge_runtime::Fx2dPresetKind::Rain;
                fx.time_of_day = 0.72;
            } else if lower.contains("snow") || self.prompt.contains("雪") {
                fx.preset = forge_runtime::Fx2dPresetKind::Snow;
                fx.time_of_day = 0.60;
            } else if lower.contains("petal")
                || lower.contains("forest")
                || self.prompt.contains("森林")
                || self.prompt.contains("花")
            {
                fx.preset = forge_runtime::Fx2dPresetKind::Petals;
                fx.time_of_day = 0.48;
            } else if lower.contains("dungeon")
                || lower.contains("torch")
                || self.prompt.contains("地牢")
                || self.prompt.contains("火把")
            {
                fx.preset = forge_runtime::Fx2dPresetKind::Fireflies;
                fx.time_of_day = 0.86;
            }
            if let Ok(fx_json) = serde_json::to_string_pretty(&fx) {
                edits.push(ProposalFilePatch {
                    rel_path: forge_runtime::DEFAULT_FX_DOC_REL.into(),
                    kind: FileEditKind::Modify,
                    new_content: fx_json,
                });
            }
        }

        // Customize 3D gameplay config for View3d starter projects.
        if orig.contains("view-3d")
            && ctx
                .authorized_files
                .contains_key(forge_runtime::DEFAULT_GAMEPLAY3D_REL)
        {
            let mut gp3d = ctx
                .authorized_files
                .get(forge_runtime::DEFAULT_GAMEPLAY3D_REL)
                .and_then(|s| serde_json::from_str::<forge_runtime::ForgeGameplay3dDoc>(s).ok())
                .unwrap_or_else(forge_runtime::ForgeGameplay3dDoc::skybeacon_preset);
            gp3d.title = self.title.clone();
            gp3d.atmosphere = desired_3d_atmo;
            if let Ok(gp3d_json) = serde_json::to_string_pretty(&gp3d) {
                edits.push(ProposalFilePatch {
                    rel_path: forge_runtime::DEFAULT_GAMEPLAY3D_REL.into(),
                    kind: FileEditKind::Modify,
                    new_content: gp3d_json,
                });
            }
        }

        on_event(StreamEvent::MessageStart {
            id: job_id.to_string(),
            model: self.name().to_string(),
        });

        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.to_string(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits,
            assets: Vec::new(),
            explanation: format!(
                "Customized starter template title=`{}` theme=`{}`",
                self.title, self.theme
            ),
            requested_tools: Vec::new(),
            requested_grants: Vec::new(),
        }))
    }
}

fn unique_project_target(workspace_root: &Path, slug: &str) -> PathBuf {
    let base = workspace_root.join(slug);
    if !base.exists() {
        return base;
    }
    for i in 1..=999 {
        let cand = workspace_root.join(format!("{slug}_{i}"));
        if !cand.exists() {
            return cand;
        }
    }
    workspace_root.join(format!(
        "{slug}_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(1)
    ))
}

pub struct PreparedLauncherPrototype {
    pub req: CreationRequest,
    pub slug: String,
    pub prompt: String,
    pub theme: String,
    pub provider: Arc<dyn AgentPort>,
}

/// Build the isolated `CreationRequest` and `AgentPort` for a Launcher prototype draft without writing to disk.
pub fn prepare_launcher_prototype(
    ui: &LauncherSurfaceUi,
    settings: &LauncherSettings,
    provider_override: Option<Arc<dyn AgentPort>>,
) -> Result<PreparedLauncherPrototype, PrototypeError> {
    let prompt = if ui.prompt_draft.trim().is_empty() {
        format!("Build a clean {} prototype", ui.selected_kind.as_str())
    } else {
        ui.prompt_draft.trim().to_string()
    };

    std::fs::create_dir_all(&settings.workspace_root).map_err(PrototypeError::Io)?;
    let slug = ui.sanitized_project_slug();
    let target_root = unique_project_target(&settings.workspace_root, &slug);
    let seq = NEXT_LAUNCHER_REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    let request_id = format!(
        "launch-{}-{}-{seq}",
        ui.selected_kind.as_str(),
        target_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("proj")
    );

    let req = CreationRequest {
        request_id,
        kind: ui.selected_kind,
        prompt_draft: prompt.clone(),
        target_root,
        authorized_workspace_root: settings.workspace_root.clone(),
        template_id: TemplateRegistry::launcher_default_id_for(ui.selected_kind).to_string(),
    };

    let display_title = ui.derived_display_title();
    let starter = StarterTemplateAgent::from_prompt(ui.selected_kind, &display_title, &prompt);
    let theme = starter.theme.clone();
    let provider: Arc<dyn AgentPort> = if let Some(p) = provider_override {
        p
    } else if settings.prefer_remote_provider {
        match resolve_remote_provider(settings) {
            Ok(p) => p,
            Err(_) => Arc::new(starter),
        }
    } else {
        Arc::new(starter)
    };

    Ok(PreparedLauncherPrototype {
        req,
        slug,
        prompt,
        theme,
        provider,
    })
}

/// Create a prototype from the Launcher UI via [`PrototypeCoordinator`] and open its [`ForgeAppSession`].
pub fn create_prototype_from_launcher(
    ui: &LauncherSurfaceUi,
    settings: &LauncherSettings,
    recents: &mut RecentProjectsStore,
) -> Result<ForgeAppSession, PrototypeError> {
    let prep = prepare_launcher_prototype(ui, settings, None)?;
    let mut coordinator = PrototypeCoordinator::default();
    let cancel = CancelToken::new();
    let _ = coordinator.submit_prototype(&prep.req, prep.provider.as_ref(), &cancel)?;
    coordinator.accept_prototype(&prep.req.request_id, None, recents)
}
