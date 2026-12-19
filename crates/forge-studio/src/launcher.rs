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
use iced::widget::{responsive, themer};
use iced::Color;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

mod art;
mod dialogs;
mod screen;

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

// Theme changes apply immediately. The other settings stay provisional until Save.
#[derive(Clone, Debug)]
struct LauncherFormValues {
    project_name: String,
    base_url: String,
    model: String,
    api_key_env: String,
    prefer_remote_provider: bool,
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
    before_settings_edit: Option<LauncherFormValues>,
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
            before_settings_edit: None,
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
        self.before_settings_edit = self.show_settings.then(|| self.form_values());
    }

    fn form_values(&self) -> LauncherFormValues {
        LauncherFormValues {
            project_name: self.project_name.clone(),
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            api_key_env: self.api_key_env.clone(),
            prefer_remote_provider: self.prefer_remote_provider,
        }
    }

    fn cancel_settings(&mut self) {
        self.show_settings = false;
        if let Some(saved) = self.before_settings_edit.take() {
            self.project_name = saved.project_name;
            self.base_url = saved.base_url;
            self.model = saved.model;
            self.api_key_env = saved.api_key_env;
            self.prefer_remote_provider = saved.prefer_remote_provider;
        }
    }

    pub fn derived_display_title(&self) -> String {
        let explicit = self.project_name.trim();
        if !explicit.is_empty() {
            return explicit.to_string();
        }
        let raw = self.prompt_draft.trim();
        let cleaned = strip_leading_prompt_fillers(raw);
        let candidate =
            requested_title(cleaned).unwrap_or(if cleaned.is_empty() { raw } else { cleaned });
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
        let tokens = ResolvedThemeTokens::studio(&self.theme_family, &self.theme_mode);
        let theme = tokens.iced_theme();
        themer(
            Some(theme),
            responsive(move |size| self.layout(&tokens, size)),
        )
        .into()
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
                    self.cancel_settings();
                }
            }
            LauncherMsg::ToggleSettings => {
                if self.show_settings {
                    self.cancel_settings();
                } else {
                    self.before_settings_edit = Some(self.form_values());
                    self.show_settings = true;
                    self.show_projects = false;
                }
            }
            LauncherMsg::CloseModals => {
                self.show_projects = false;
                self.cancel_settings();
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
                self.before_settings_edit = None;
                self.base_url = self.base_url.trim().to_string();
                self.model = self.model.trim().to_string();
                self.api_key_env = self.api_key_env.trim().to_string();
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
        ResolvedThemeTokens::studio(&self.theme_family, &self.theme_mode).background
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
            // The template can already provide its own world-space lanterns.
            // A weather prompt must not add (or erase) screen-space lights.
            let mut fx = serde_json::from_str::<forge_runtime::ForgeFxLightingDoc>(
                &ctx.authorized_files[forge_runtime::DEFAULT_FX_DOC_REL],
            )
            .unwrap_or_default();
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
