//! Desktop Launcher UI, starter prototype agent fallback, and provider configuration panel.

use crate::settings::LauncherSettings;
use crate::theme::{ResolvedThemeTokens, ThemeFamily, ThemeMode};
use agp::host::iced_surface::{SurfaceElement, SurfaceUi};
use forge_agent::{
    AgentError, AgentPort, CancelToken, ContextSnapshot, Proposal, ProposalFilePatch,
    ProviderConfig, ProviderReply, RealHttpProvider, SecretString, StreamEvent,
};
use forge_app::{
    CreationRequest, ForgeAppSession, PrototypeCoordinator, PrototypeError, PrototypeKind,
    RecentProjectEntry, RecentProjectsStore, TemplateRegistry,
};
use forge_project::FileEditKind;
use iced::widget::{button, column, container, row, text, text_input, themer};
use iced::{Alignment, Color, Length};
use iced_wgpu::core::widget::Id;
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
    ToggleSettings,
    BaseUrlChanged(String),
    ModelChanged(String),
    ApiKeyEnvChanged(String),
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
    pub show_settings: bool,
    pub base_url: String,
    pub model: String,
    pub api_key_env: String,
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
            project_name: "my_project".to_string(),
            prompt_draft: String::new(),
            open_project_path: String::new(),
            show_settings: false,
            base_url: settings.base_url.clone(),
            model: settings.model.clone(),
            api_key_env: settings.api_key_env.clone(),
            theme_family: settings.theme_family.clone(),
            theme_mode: settings.theme_mode.clone(),
            status_message: "Choose App / 2D Game / 3D Game and describe your prototype."
                .to_string(),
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
        self.theme_family = settings.theme_family.clone();
        self.theme_mode = settings.theme_mode.clone();
        self.recent_entries = recents.to_vec();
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

impl SurfaceUi for LauncherSurfaceUi {
    type Message = LauncherMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let tokens = ResolvedThemeTokens::resolve(&self.theme_family, &self.theme_mode);
        let t_kind = tokens.clone();
        let kind_badge = |kind: PrototypeKind, label: &'static str| {
            let active = self.selected_kind == kind;
            let txt = if active {
                format!("{label} *")
            } else {
                label.to_string()
            };
            let tk = t_kind.clone();
            button(text(txt).size(13))
                .on_press(LauncherMsg::SelectKind(kind))
                .style(move |_, status| tk.button_tab_style(active, status))
        };

        let t_hdr_btn = tokens.clone();
        let header = row![
            text("AutoForge V2 Studio Launcher")
                .size(26)
                .color(tokens.foreground),
            container(
                text(format!(
                    "AutoUI · {} ({})",
                    tokens.family.as_str(),
                    tokens.mode.as_str()
                ))
                .size(11)
            )
            .padding([4, 8])
            .style({
                let t = tokens.clone();
                move |_| t.surface_badge()
            }),
            container(text("")).width(Length::Fill),
            container(
                button(
                    text(if self.show_settings {
                        "Hide Settings"
                    } else {
                        "Settings & Theme"
                    })
                    .size(13),
                )
                .on_press(LauncherMsg::ToggleSettings)
                .style(move |_, status| t_hdr_btn.button_secondary_style(status))
            )
            .id(Id::from("launcher-settings-toggle")),
        ]
        .spacing(12)
        .align_y(Alignment::Center);

        let kind_row = row![
            text("Project Kind:")
                .size(14)
                .color(tokens.muted_foreground),
            container(kind_badge(PrototypeKind::App, "App")).id(Id::from("kind-app")),
            container(kind_badge(PrototypeKind::Game2D, "2D Game")).id(Id::from("kind-game2d")),
            container(kind_badge(PrototypeKind::Game3D, "3D Game")).id(Id::from("kind-game3d")),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let t_in1 = tokens.clone();
        let name_input = container(
            text_input(
                "Project folder name (e.g. lantern_island)",
                &self.project_name,
            )
            .on_input(LauncherMsg::ProjectNameChanged)
            .style(move |_, status| t_in1.text_input_style(status))
            .padding(8),
        )
        .id(Id::from("launcher-project-name"))
        .width(Length::Fill);

        let t_in2 = tokens.clone();
        let prompt_input = container(
            text_input(
                "Describe what to build (e.g. ocean notes app or sunlit 3D beacon)...",
                &self.prompt_draft,
            )
            .on_input(LauncherMsg::PromptChanged)
            .style(move |_, status| t_in2.text_input_style(status))
            .padding(8),
        )
        .id(Id::from("launcher-prompt"))
        .width(Length::Fill);

        let t_create = tokens.clone();
        let create_btn = container(
            button(text("Create Prototype").size(14))
                .on_press(LauncherMsg::CreatePrototype)
                .style(move |_, status| t_create.button_primary_style(status)),
        )
        .id(Id::from("launcher-create"));

        let mut action_row = row![create_btn].spacing(10);
        if self.trial_in_flight {
            let t_cancel = tokens.clone();
            action_row = action_row.push(
                container(
                    button(text("Cancel Generation").size(13))
                        .on_press(LauncherMsg::CancelTrial)
                        .style(move |_, status| t_cancel.button_destructive_style(status)),
                )
                .id(Id::from("launcher-trial-cancel")),
            );
        }

        let mut left_col = column![
            kind_row,
            text("Project Folder Name")
                .size(13)
                .color(tokens.muted_foreground),
            name_input,
            text("Prompt").size(13).color(tokens.muted_foreground),
            prompt_input,
            action_row,
        ]
        .spacing(10)
        .width(Length::FillPortion(3));

        if self.trial_in_flight && !self.trial_stage.is_empty() {
            left_col = left_col.push(
                text(format!("Staging Trial: {}", self.trial_stage))
                    .size(12)
                    .color(tokens.info),
            );
        }

        if let Some(trial) = &self.trial {
            let t_tri1 = tokens.clone();
            let t_tri2 = tokens.clone();
            let t_tri3 = tokens.clone();
            let t_card = tokens.clone();
            let trial_card = container(
                column![
                    text(format!(
                        "Prototype Trial: {} [{} · theme={}]",
                        trial.title,
                        trial.kind.as_str(),
                        trial.theme
                    ))
                    .size(14),
                    text(format!("Prompt: {}", trial.prompt))
                        .size(12)
                        .color(tokens.muted_foreground),
                    text(format!(
                        "Live Preview ({} interactions): {}",
                        trial.interactions, trial.observation_summary
                    ))
                    .size(12),
                    row![
                        container(
                            button(text("Try Interaction").size(12))
                                .on_press(LauncherMsg::TrialInteract)
                                .style(move |_, status| t_tri1.button_secondary_style(status))
                        )
                        .id(Id::from("launcher-trial-interact")),
                        container(
                            button(text("Accept & Create Project").size(12))
                                .on_press(LauncherMsg::TrialAccept)
                                .style(move |_, status| t_tri2.button_primary_style(status))
                        )
                        .id(Id::from("launcher-trial-accept")),
                        container(
                            button(text("Discard / Retry Prompt").size(12))
                                .on_press(LauncherMsg::TrialDiscard)
                                .style(move |_, status| t_tri3.button_destructive_style(status))
                        )
                        .id(Id::from("launcher-trial-discard")),
                    ]
                    .spacing(8),
                ]
                .spacing(6),
            )
            .id(Id::from("launcher-trial-card"))
            .padding(12)
            .style(move |_| t_card.surface_muted_banner(t_card.success));
            left_col = left_col.push(trial_card);
        }

        if self.show_settings {
            let active_family = ThemeFamily::from_name(&self.theme_family);
            let active_mode = ThemeMode::from_name(&self.theme_mode);
            let fam_btn = |fam_id: &'static str, label: &'static str| {
                let is_act = active_family == ThemeFamily::from_name(fam_id);
                let tf = tokens.clone();
                container(
                    button(
                        text(if is_act {
                            format!("{label} *")
                        } else {
                            label.to_string()
                        })
                        .size(11),
                    )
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
                    button(
                        text(if is_act {
                            format!("{label} *")
                        } else {
                            label.to_string()
                        })
                        .size(11),
                    )
                    .on_press(LauncherMsg::SelectThemeMode(m_id.to_string()))
                    .style(move |_, status| tm.button_tab_style(is_act, status)),
                )
                .id(Id::from(format!("launcher-theme-mode-{m_id}")))
            };
            let t_s1 = tokens.clone();
            let t_s2 = tokens.clone();
            let t_s3 = tokens.clone();
            let t_save = tokens.clone();
            let t_panel = tokens.clone();
            let settings_panel = container(
                column![
                    text("AutoUI Studio Theme & Settings").size(14),
                    row![
                        text("Theme:").size(11).color(tokens.muted_foreground),
                        fam_btn("stella", "Stella"),
                        fam_btn("Auto", "Auto"),
                        fam_btn("Solarized", "Solarized"),
                        fam_btn("scaffold", "Scaffold"),
                        fam_btn("zinc", "Zinc"),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                    row![
                        text("Mode:").size(11).color(tokens.muted_foreground),
                        mode_btn("dark", "Dark"),
                        mode_btn("light", "Light"),
                        mode_btn("system", "System"),
                    ]
                    .spacing(5)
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
                                .padding(4),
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
                                .padding(4),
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
                                .padding(4),
                        )
                        .id(Id::from("settings-api-key-env"))
                        .width(Length::Fill),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    row![
                        container(
                            button(text("Save Settings").size(12))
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
                .spacing(5),
            )
            .padding(10)
            .style(move |_| t_panel.surface_card());
            left_col = left_col.push(settings_panel);
        }

        let t_open_in = tokens.clone();
        let t_browse = tokens.clone();
        let t_open = tokens.clone();
        let mut recents_col = column![
            text("Open Existing Project").size(15),
            row![
                container(
                    text_input(
                        "Path to existing project folder...",
                        &self.open_project_path
                    )
                    .on_input(LauncherMsg::OpenPathChanged)
                    .style(move |_, status| t_open_in.text_input_style(status))
                    .padding(6),
                )
                .id(Id::from("launcher-open-path"))
                .width(Length::Fill),
                container(
                    button(text("Browse...").size(12))
                        .on_press(LauncherMsg::BrowseOpenPath)
                        .style(move |_, status| t_browse.button_secondary_style(status)),
                )
                .id(Id::from("launcher-browse-btn")),
                container(
                    button(text("Open Project").size(12))
                        .on_press(LauncherMsg::OpenProjectPath)
                        .style(move |_, status| t_open.button_primary_style(status)),
                )
                .id(Id::from("launcher-open-btn")),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text("Recent Projects").size(16),
        ]
        .spacing(8);
        if self.recent_entries.is_empty() {
            recents_col = recents_col.push(
                text("No recent projects yet.")
                    .size(13)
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
                let btn = container(
                    button(text(label).size(12))
                        .on_press(LauncherMsg::OpenRecent(idx))
                        .style(move |_, status| t_rec.button_secondary_style(status)),
                )
                .id(Id::from(format!("recent-{idx}")))
                .width(Length::Fill);
                recents_col = recents_col.push(btn);
            }
        }

        let t_rec_box = tokens.clone();
        let recents_box = container(recents_col)
            .id(Id::from("launcher-recents"))
            .padding(12)
            .width(Length::FillPortion(2))
            .style(move |_| t_rec_box.surface_card());

        let t_status = tokens.clone();
        let status_bar = container(text(&self.status_message).size(13))
            .padding(8)
            .width(Length::Fill)
            .style(move |_| t_status.surface_toolbar());

        let t_root = tokens.clone();
        let root: SurfaceElement<'_, Self::Message> = container(
            column![
                header,
                row![left_col, recents_box].spacing(20).height(Length::Fill),
                status_bar,
            ]
            .spacing(16)
            .height(Length::Fill),
        )
        .padding(24)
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
            LauncherMsg::ToggleSettings => self.show_settings = !self.show_settings,
            LauncherMsg::BaseUrlChanged(v) => self.base_url = v,
            LauncherMsg::ModelChanged(v) => self.model = v,
            LauncherMsg::ApiKeyEnvChanged(v) => self.api_key_env = v,
            LauncherMsg::SelectThemeFamily(fam) => {
                self.theme_family = ThemeFamily::from_name(&fam).as_str().to_string();
                self.pending_cmd = Some(LauncherCommand::ThemeChanged);
            }
            LauncherMsg::SelectThemeMode(mode) => {
                self.theme_mode = ThemeMode::from_name(&mode).as_str().to_string();
                self.pending_cmd = Some(LauncherCommand::ThemeChanged);
            }
            LauncherMsg::SaveSettings => {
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
}

impl StarterTemplateAgent {
    pub fn from_prompt(kind: PrototypeKind, project_name: &str, prompt: &str) -> Self {
        let lower = prompt.to_ascii_lowercase();
        let theme = if lower.contains("amber") || lower.contains("sunset") || lower.contains("gold")
        {
            "amber"
        } else if lower.contains("forest") || lower.contains("green") || lower.contains("village") {
            "green"
        } else if lower.contains("crimson") || lower.contains("red") {
            "red"
        } else if lower.contains("purple") || lower.contains("violet") {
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
        let rel = "src/front/app.at";
        let orig = ctx.authorized_files.get(rel).cloned().ok_or_else(|| {
            AgentError::ProviderError(format!("missing `{rel}` in template snapshot"))
        })?;
        let patched = orig
            .replace("Untitled App", &self.title)
            .replace("Untitled 2D Game", &self.title)
            .replace("Untitled 3D Game", &self.title)
            .replace("neutral", &self.theme)
            .replace("warm-village", &self.theme)
            .replace("sunlit-island", &self.theme)
            .replace("App prototype ready", &format!("{} ready", self.title));

        on_event(StreamEvent::MessageStart {
            id: job_id.to_string(),
            model: self.name().to_string(),
        });

        Ok(ProviderReply::Proposed(Proposal {
            job_id: job_id.to_string(),
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
            scope: ctx.scope.clone(),
            edits: vec![ProposalFilePatch {
                rel_path: rel.to_string(),
                kind: FileEditKind::Modify,
                new_content: patched,
            }],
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
        template_id: TemplateRegistry::default_id_for(ui.selected_kind).to_string(),
    };

    let starter = StarterTemplateAgent::from_prompt(ui.selected_kind, &slug, &prompt);
    let theme = starter.theme.clone();
    let provider: Arc<dyn AgentPort> = if let Some(p) = provider_override {
        p
    } else if settings.prefer_remote_provider {
        if let Ok(key) = std::env::var(&settings.api_key_env) {
            if !key.trim().is_empty() {
                Arc::new(RealHttpProvider::new(ProviderConfig {
                    base_url: settings.base_url.clone(),
                    model: settings.model.clone(),
                    api_key: SecretString::new(key),
                    timeout_secs: 60,
                }))
            } else {
                Arc::new(starter)
            }
        } else {
            Arc::new(starter)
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
