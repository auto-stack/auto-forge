//! Isolated user-level settings and recent-projects path management for `auto-forge.exe`.
//!
//! All provider configuration (`base_url`, `model`, `api_key_env`) and recents history live
//! strictly under the Studio user home directory (or `--home <dir>`), never inside `.at`
//! sources, project directories, `.forge/`, or product export bundles.

use forge_agent::{AgentPort, ProviderConfig, RealHttpProvider, SecretString};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const REMOTE_AI_OFF: &str =
    "Remote AI is off. Enable it in Home → Settings to send a request.";

fn default_theme_family() -> String {
    "stella".to_string()
}

fn default_theme_mode() -> String {
    "dark".to_string()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherSettings {
    pub base_url: String,
    pub model: String,
    pub api_key_env: String,
    pub workspace_root: PathBuf,
    pub prefer_remote_provider: bool,
    #[serde(default = "default_theme_family")]
    pub theme_family: String,
    #[serde(default = "default_theme_mode")]
    pub theme_mode: String,
}

impl LauncherSettings {
    pub fn default_for_home(home: &Path) -> Self {
        Self {
            base_url: "https://ark.cn-beijing.volces.com/api/v3".to_string(),
            model: "doubao-seed-1-6".to_string(),
            api_key_env: "AUTOFORGE_API_KEY".to_string(),
            workspace_root: home.join("projects"),
            prefer_remote_provider: false,
            theme_family: default_theme_family(),
            theme_mode: default_theme_mode(),
        }
    }
}

pub fn resolve_studio_home(cli_home: Option<&Path>) -> PathBuf {
    if let Some(p) = cli_home {
        return p.to_path_buf();
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local_app_data).join("AutoForge");
    }
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return PathBuf::from(home).join(".autoforge");
    }
    PathBuf::from(".autoforge-home")
}

pub fn settings_path(home: &Path) -> PathBuf {
    home.join("settings.json")
}

pub fn recent_store_path(home: &Path) -> PathBuf {
    home.join("recent-projects.json")
}

pub fn load_settings(home: &Path) -> LauncherSettings {
    let path = settings_path(home);
    if path.is_file() {
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(parsed) = serde_json::from_str::<LauncherSettings>(&raw) {
                return parsed;
            }
        }
    }
    LauncherSettings::default_for_home(home)
}

pub fn save_settings(home: &Path, settings: &LauncherSettings) -> std::io::Result<()> {
    fs::create_dir_all(home)?;
    let bytes = serde_json::to_vec_pretty(settings)?;
    fs::write(settings_path(home), bytes)?;
    Ok(())
}

/// Check if either configured env vars or `~/.arkcli/config.yaml` can provide a live AI key.
pub fn detect_live_provider_available(settings: &LauncherSettings) -> bool {
    resolve_remote_provider(settings).is_ok()
}

/// Single authoritative remote provider resolution chain across Launcher & Studio:
/// explicit `settings.api_key_env` + `base_url`/`model` -> `RealHttpProvider::from_env_or_arkcli()`.
pub fn resolve_remote_provider(settings: &LauncherSettings) -> Result<Arc<dyn AgentPort>, String> {
    let env_name = settings.api_key_env.trim();
    let env_val = if env_name.is_empty() {
        None
    } else {
        std::env::var(env_name)
            .ok()
            .filter(|v| !v.trim().is_empty())
    };
    if let (Some(api_key), false, false) = (
        env_val,
        settings.base_url.trim().is_empty(),
        settings.model.trim().is_empty(),
    ) {
        return Ok(Arc::new(RealHttpProvider::new(ProviderConfig {
            base_url: settings.base_url.trim().to_string(),
            model: settings.model.trim().to_string(),
            api_key: SecretString::new(api_key),
            timeout_secs: ProviderConfig::request_timeout_secs(120),
        })));
    }
    RealHttpProvider::from_env_or_arkcli()
        .map(|p| Arc::new(p) as Arc<dyn AgentPort>)
        .map_err(|e| {
            format!(
                "AI provider not configured ({e}); set `{}` or configure ~/.arkcli/config.yaml",
                if env_name.is_empty() {
                    "AUTOFORGE_API_KEY"
                } else {
                    env_name
                }
            )
        })
}
