//! Desktop Launcher UI, starter prototype agent fallback, and provider configuration panel.

use crate::settings::LauncherSettings;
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
use iced::widget::{button, column, container, row, text, text_input};
use iced::{Alignment, Border, Color, Length};
use iced_wgpu::core::widget::Id;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub enum LauncherMsg {
    SelectKind(PrototypeKind),
    ProjectNameChanged(String),
    PromptChanged(String),
    ToggleSettings,
    BaseUrlChanged(String),
    ModelChanged(String),
    ApiKeyEnvChanged(String),
    SaveSettings,
    CreatePrototype,
    OpenRecent(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherCommand {
    CreatePrototype,
    SaveSettings,
    OpenRecent(usize),
}

/// Iced `SurfaceUi` rendering the zero-argument Studio Launcher & local settings drawer.
#[derive(Clone, Debug)]
pub struct LauncherSurfaceUi {
    pub selected_kind: PrototypeKind,
    pub project_name: String,
    pub prompt_draft: String,
    pub show_settings: bool,
    pub base_url: String,
    pub model: String,
    pub api_key_env: String,
    pub status_message: String,
    pub recent_entries: Vec<RecentProjectEntry>,
    pub pending_cmd: Option<LauncherCommand>,
}

impl LauncherSurfaceUi {
    pub fn new(settings: &LauncherSettings, recents: &[RecentProjectEntry]) -> Self {
        Self {
            selected_kind: PrototypeKind::App,
            project_name: "my_project".to_string(),
            prompt_draft: String::new(),
            show_settings: false,
            base_url: settings.base_url.clone(),
            model: settings.model.clone(),
            api_key_env: settings.api_key_env.clone(),
            status_message: "Choose App / 2D Game / 3D Game and describe your prototype."
                .to_string(),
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
        let kind_badge = |kind: PrototypeKind, label: &'static str| {
            let active = self.selected_kind == kind;
            let txt = if active {
                format!("{label} *")
            } else {
                label.to_string()
            };
            button(text(txt)).on_press(LauncherMsg::SelectKind(kind))
        };

        let header = row![
            text("AutoForge V2 Studio Launcher").size(26),
            container(text("")).width(Length::Fill),
            container(
                button(text(if self.show_settings {
                    "Hide Settings"
                } else {
                    "Provider Settings"
                }))
                .on_press(LauncherMsg::ToggleSettings)
            )
            .id(Id::from("launcher-settings-toggle")),
        ]
        .spacing(12)
        .align_y(Alignment::Center);

        let kind_row = row![
            text("Project Kind:").size(14),
            container(kind_badge(PrototypeKind::App, "App")).id(Id::from("kind-app")),
            container(kind_badge(PrototypeKind::Game2D, "2D Game")).id(Id::from("kind-game2d")),
            container(kind_badge(PrototypeKind::Game3D, "3D Game")).id(Id::from("kind-game3d")),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let name_input = container(
            text_input(
                "Project folder name (e.g. lantern_island)",
                &self.project_name,
            )
            .on_input(LauncherMsg::ProjectNameChanged)
            .padding(8),
        )
        .id(Id::from("launcher-project-name"))
        .width(Length::Fill);

        let prompt_input = container(
            text_input(
                "Describe what to build (e.g. ocean notes app or sunlit 3D beacon)...",
                &self.prompt_draft,
            )
            .on_input(LauncherMsg::PromptChanged)
            .padding(8),
        )
        .id(Id::from("launcher-prompt"))
        .width(Length::Fill);

        let create_btn =
            container(button(text("Create Prototype")).on_press(LauncherMsg::CreatePrototype))
                .id(Id::from("launcher-create"));

        let mut left_col = column![
            kind_row,
            text("Project Folder Name").size(13),
            name_input,
            text("Prompt").size(13),
            prompt_input,
            row![create_btn].spacing(10),
        ]
        .spacing(10)
        .width(Length::FillPortion(3));

        if self.show_settings {
            let settings_panel = container(
                column![
                    text("Local Provider Settings (User Home Isolated)").size(15),
                    text("Base URL").size(12),
                    container(
                        text_input("https://...", &self.base_url)
                            .on_input(LauncherMsg::BaseUrlChanged)
                            .padding(6),
                    )
                    .id(Id::from("settings-base-url")),
                    text("Model").size(12),
                    container(
                        text_input("model id", &self.model)
                            .on_input(LauncherMsg::ModelChanged)
                            .padding(6),
                    )
                    .id(Id::from("settings-model")),
                    text("API Key Env Var Name (value stays outside project files)").size(12),
                    container(
                        text_input("AUTOFORGE_API_KEY", &self.api_key_env)
                            .on_input(LauncherMsg::ApiKeyEnvChanged)
                            .padding(6),
                    )
                    .id(Id::from("settings-api-key-env")),
                    container(button(text("Save Settings")).on_press(LauncherMsg::SaveSettings))
                        .id(Id::from("settings-save")),
                ]
                .spacing(6),
            )
            .padding(12)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.14, 0.17, 0.24))),
                border: Border {
                    color: Color::from_rgb(0.32, 0.48, 0.82),
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            });
            left_col = left_col.push(settings_panel);
        }

        let mut recents_col = column![text("Recent Projects").size(16)].spacing(8);
        if self.recent_entries.is_empty() {
            recents_col = recents_col.push(text("No recent projects yet.").size(13));
        } else {
            for (idx, entry) in self.recent_entries.iter().take(6).enumerate() {
                let label = format!(
                    "{} [{}] r{} — {}",
                    entry.title,
                    entry.kind.as_str(),
                    entry.revision_seq,
                    entry.root.display()
                );
                let btn = container(button(text(label)).on_press(LauncherMsg::OpenRecent(idx)))
                    .id(Id::from(format!("recent-{idx}")))
                    .width(Length::Fill);
                recents_col = recents_col.push(btn);
            }
        }

        let recents_box = container(recents_col)
            .id(Id::from("launcher-recents"))
            .padding(12)
            .width(Length::FillPortion(2))
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.12, 0.15, 0.21))),
                border: Border {
                    color: Color::from_rgb(0.28, 0.34, 0.46),
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            });

        let status_bar = container(text(&self.status_message).size(13))
            .padding(8)
            .width(Length::Fill)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.10, 0.12, 0.17))),
                ..Default::default()
            });

        container(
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
        .style(|_| iced::widget::container::Style {
            text_color: Some(Color::from_rgb(0.93, 0.96, 1.0)),
            ..Default::default()
        })
        .into()
    }

    fn update(&mut self, message: Self::Message) {
        match message {
            LauncherMsg::SelectKind(kind) => self.selected_kind = kind,
            LauncherMsg::ProjectNameChanged(v) => self.project_name = v,
            LauncherMsg::PromptChanged(v) => self.prompt_draft = v,
            LauncherMsg::ToggleSettings => self.show_settings = !self.show_settings,
            LauncherMsg::BaseUrlChanged(v) => self.base_url = v,
            LauncherMsg::ModelChanged(v) => self.model = v,
            LauncherMsg::ApiKeyEnvChanged(v) => self.api_key_env = v,
            LauncherMsg::SaveSettings => {
                self.pending_cmd = Some(LauncherCommand::SaveSettings);
            }
            LauncherMsg::CreatePrototype => {
                self.pending_cmd = Some(LauncherCommand::CreatePrototype);
            }
            LauncherMsg::OpenRecent(idx) => {
                self.pending_cmd = Some(LauncherCommand::OpenRecent(idx));
            }
        }
    }

    fn background(&self) -> Color {
        Color::from_rgb(0.08, 0.10, 0.14)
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

/// Create a prototype from the Launcher UI via [`PrototypeCoordinator`] and open its [`ForgeAppSession`].
pub fn create_prototype_from_launcher(
    ui: &LauncherSurfaceUi,
    settings: &LauncherSettings,
    recents: &mut RecentProjectsStore,
) -> Result<ForgeAppSession, PrototypeError> {
    let prompt = if ui.prompt_draft.trim().is_empty() {
        format!("Build a clean {} prototype", ui.selected_kind.as_str())
    } else {
        ui.prompt_draft.trim().to_string()
    };

    std::fs::create_dir_all(&settings.workspace_root).map_err(PrototypeError::Io)?;
    let slug = ui.sanitized_project_slug();
    let target_root = unique_project_target(&settings.workspace_root, &slug);
    let request_id = format!(
        "launch-{}-{}",
        ui.selected_kind.as_str(),
        target_root
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("proj")
    );

    let req = CreationRequest {
        request_id: request_id.clone(),
        kind: ui.selected_kind,
        prompt_draft: prompt.clone(),
        target_root: target_root.clone(),
        authorized_workspace_root: settings.workspace_root.clone(),
        template_id: TemplateRegistry::default_id_for(ui.selected_kind).to_string(),
    };

    let mut coordinator = PrototypeCoordinator::default();
    let cancel = CancelToken::new();

    if settings.prefer_remote_provider {
        if let Ok(key) = std::env::var(&settings.api_key_env) {
            if !key.trim().is_empty() {
                let provider = RealHttpProvider::new(ProviderConfig {
                    base_url: settings.base_url.clone(),
                    model: settings.model.clone(),
                    api_key: SecretString::new(key),
                    timeout_secs: 60,
                });
                let _ = coordinator.submit_prototype(&req, &provider, &cancel)?;
                return coordinator.accept_prototype(&request_id, None, recents);
            }
        }
    }

    let starter = StarterTemplateAgent::from_prompt(ui.selected_kind, &slug, &prompt);
    let _ = coordinator.submit_prototype(&req, &starter, &cancel)?;
    coordinator.accept_prototype(&request_id, None, recents)
}
