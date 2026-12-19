use crate::protocol::{
    AgentError, ClarificationQuestion, ContentBlockDelta, ContextSnapshot, Proposal,
    ProposalAssetDecl, ProposalFilePatch, StreamEvent,
};
use crate::secret::{redact_secrets, SecretString};
use forge_project::FileEditKind;
use serde::Deserialize;
use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    cancelled: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

#[derive(Clone, Debug)]
pub enum ProviderReply {
    Clarify(ClarificationQuestion),
    Proposed(Proposal),
    Cancelled,
}

pub trait AgentPort: Send + Sync {
    fn name(&self) -> &str;

    fn propose(
        &self,
        job_id: &str,
        ctx: &ContextSnapshot,
        user_prompt: &str,
        cancel: &CancelToken,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderReply, AgentError>;
}

#[derive(Clone, Debug)]
pub struct ProviderConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: SecretString,
    pub timeout_secs: u64,
}

impl ProviderConfig {
    /// The HTTP deadline covers the entire stream, including model generation.
    pub fn request_timeout_secs(default: u64) -> u64 {
        Self::parse_timeout_secs(
            std::env::var("AUTOFORGE_LLM_TIMEOUT_SECS").ok().as_deref(),
            default,
        )
    }

    fn parse_timeout_secs(value: Option<&str>, default: u64) -> u64 {
        value
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|seconds| (1..=600).contains(seconds))
            .unwrap_or(default)
    }

    pub fn from_env_or_arkcli() -> Result<Self, AgentError> {
        let env_key = std::env::var("AUTOFORGE_API_KEY")
            .ok()
            .or_else(|| std::env::var("ARK_API_KEY").ok())
            .or_else(|| std::env::var("OPENAI_API_KEY").ok())
            .filter(|s| !s.trim().is_empty());

        let env_url = std::env::var("AUTOFORGE_BASE_URL")
            .ok()
            .or_else(|| std::env::var("ARK_BASE_URL").ok())
            .or_else(|| std::env::var("OPENAI_BASE_URL").ok())
            .filter(|s| !s.trim().is_empty());

        let env_model = std::env::var("AUTOFORGE_MODEL")
            .ok()
            .or_else(|| std::env::var("ARK_MODEL").ok())
            .filter(|s| !s.trim().is_empty());

        if let Some(key) = env_key {
            return Ok(Self {
                base_url: env_url
                    .unwrap_or_else(|| "https://ark.cn-beijing.volces.com/api/plan/v3".into()),
                model: env_model.unwrap_or_else(|| "doubao-seed-evolving".into()),
                api_key: SecretString::new(key),
                timeout_secs: Self::request_timeout_secs(90),
            });
        }

        // Fall back to `~/.arkcli` local configuration (API key stays in SecretString).
        let home = user_home_dir().ok_or_else(|| {
            AgentError::ProviderNotConfigured("cannot resolve user home directory".into())
        })?;
        let ark_dir = home.join(".arkcli");
        let cfg_path = ark_dir.join("config.yaml");
        if !cfg_path.exists() {
            return Err(AgentError::ProviderNotConfigured(
                "no AUTOFORGE_API_KEY/ARK_API_KEY env var and no ~/.arkcli/config.yaml".into(),
            ));
        }

        let cfg_text = fs::read_to_string(&cfg_path)?;
        let mut model = env_model.unwrap_or_else(|| "doubao-seed-evolving".into());
        let mut base_url =
            env_url.unwrap_or_else(|| "https://ark.cn-beijing.volces.com/api/plan/v3".into());
        let mut account_id: Option<String> = None;
        let mut profile_api_key: Option<String> = None;
        let mut in_text_resource = false;

        for line in cfg_text.lines() {
            let trimmed = line.trim();
            if trimmed == "text:" {
                in_text_resource = true;
                continue;
            } else if matches!(trimmed, "image:" | "video:" | "audio:") {
                in_text_resource = false;
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("api_key:") {
                let k = rest.trim().trim_matches(|c| c == '"' || c == '\'');
                if !k.is_empty() && profile_api_key.is_none() {
                    profile_api_key = Some(k.to_string());
                }
            } else if let Some(rest) = trimmed.strip_prefix("anthropic_base_url:") {
                let u = rest.trim().trim_matches(|c| c == '"' || c == '\'');
                if !u.is_empty() && std::env::var("AUTOFORGE_BASE_URL").is_err() {
                    base_url = format!("{}/v3", u.trim_end_matches('/'));
                }
            } else if in_text_resource {
                if let Some(rest) = trimmed.strip_prefix("default:") {
                    let m = rest.trim().trim_matches(|c| c == '"' || c == '\'');
                    if !m.is_empty() && std::env::var("AUTOFORGE_MODEL").is_err() {
                        model = m.to_string();
                    }
                    in_text_resource = false;
                }
            } else if let Some(rest) = trimmed.strip_prefix("owner_trn:") {
                // trn:iam::2125401993:root -> volc-2125401993
                if let Some(uid) = rest.trim().split(':').nth(3) {
                    if !uid.is_empty() {
                        account_id = Some(format!("volc-{uid}"));
                    }
                }
            }
        }

        let identities_dir = ark_dir.join("identities");
        let mut api_key: Option<String> = profile_api_key;

        if api_key.is_none() {
            if let Some(acc) = &account_id {
                let candidate = identities_dir.join(acc).join("apikey.json");
                if candidate.exists() {
                    api_key = read_api_key_json(&candidate)?;
                }
            }
        }
        if api_key.is_none() && identities_dir.exists() {
            for entry in fs::read_dir(&identities_dir)? {
                let entry = entry?;
                let candidate = entry.path().join("apikey.json");
                if candidate.exists() {
                    if let Some(k) = read_api_key_json(&candidate)? {
                        api_key = Some(k);
                        break;
                    }
                }
            }
        }

        let key = api_key.ok_or_else(|| {
            AgentError::ProviderNotConfigured(
                "no API key found in ~/.arkcli/identities/*/apikey.json".into(),
            )
        })?;

        Ok(Self {
            base_url,
            model,
            api_key: SecretString::new(key),
            timeout_secs: Self::request_timeout_secs(120),
        })
    }
}

#[test]
fn stream_deadline_accepts_only_bounded_seconds_and_preserves_provider_defaults() {
    for default in [90, 120] {
        for raw in [
            None,
            Some(""),
            Some("0"),
            Some("-1"),
            Some("601"),
            Some("no"),
        ] {
            assert_eq!(ProviderConfig::parse_timeout_secs(raw, default), default);
        }
        for seconds in [1, 300, 600] {
            let raw = format!(" {seconds} ");
            assert_eq!(
                ProviderConfig::parse_timeout_secs(Some(&raw), default),
                seconds
            );
        }
    }
}

fn user_home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
}

fn read_api_key_json(path: &PathBuf) -> Result<Option<String>, AgentError> {
    #[derive(Deserialize)]
    struct ApiKeyFile {
        api_key: Option<String>,
    }
    let raw = fs::read_to_string(path)?;
    let parsed: ApiKeyFile = serde_json::from_str(&raw)?;
    Ok(parsed.api_key.filter(|s| !s.trim().is_empty()))
}

pub struct RealHttpProvider {
    pub config: ProviderConfig,
}

impl RealHttpProvider {
    pub fn new(config: ProviderConfig) -> Self {
        Self { config }
    }

    pub fn from_env_or_arkcli() -> Result<Self, AgentError> {
        Ok(Self::new(ProviderConfig::from_env_or_arkcli()?))
    }

    pub fn build_system_prompt() -> &'static str {
        APP_SYSTEM_PROMPT
    }

    /// Build a profile-aware system prompt tailored to App (`UiWidget`), 2D Game (`Scene2D`),
    /// or 3D Scene (`View3d`) projects, including Wave 4 DSL and `assets/*.json` contracts.
    pub fn build_system_prompt_for(ctx: &ContextSnapshot) -> String {
        let mut is_2d = ctx.authorized_files.values().any(|s| s.contains("view-2d"));
        let mut is_3d = ctx.authorized_files.values().any(|s| s.contains("view-3d"));
        if let crate::protocol::TargetScope::EmptyBaseline { project_kind } = &ctx.scope {
            match project_kind.as_str() {
                "game-2d" => is_2d = true,
                "game-3d" => is_3d = true,
                _ => {}
            }
        }
        if is_3d {
            VIEW3D_SYSTEM_PROMPT.to_string()
        } else if is_2d {
            SCENE2D_SYSTEM_PROMPT.to_string()
        } else {
            APP_SYSTEM_PROMPT.to_string()
        }
    }

    fn build_user_prompt(ctx: &ContextSnapshot, user_prompt: &str) -> String {
        let mut msg = String::new();
        msg.push_str(&format!("Project: {}\n", ctx.project_id));
        msg.push_str(&format!("Revision: {}\n", ctx.base_revision.seq));
        msg.push_str(&format!("Page/Scene: {}\n", ctx.page_or_scene));
        msg.push_str(&format!("Scope: {:?}\n", ctx.scope));
        if !ctx.confirmed_preferences.is_empty() {
            msg.push_str("Confirmed Preferences:\n");
            for p in &ctx.confirmed_preferences {
                msg.push_str(&format!("- {p}\n"));
            }
        }
        if !ctx.diagnostics.is_empty() {
            msg.push_str("Previous compile/verify diagnostics to fix:\n");
            for d in &ctx.diagnostics {
                msg.push_str(&format!(
                    "- {}:{}..{} [{}]: {}\n",
                    d.rel_path, d.start, d.end, d.code, d.message
                ));
            }
        }
        msg.push_str("\nAuthorized Project Files:\n");
        for (path, content) in &ctx.authorized_files {
            // ContextSnapshot is public and can be constructed outside the orchestrator.
            if !matches!(
                ctx.scope,
                crate::protocol::TargetScope::EmptyBaseline { .. }
            ) && path.eq_ignore_ascii_case("app_data.json")
            {
                continue;
            }
            msg.push_str(&format!("--- {path} ---\n{content}\n"));
        }
        msg.push_str(&format!("\nUser Request:\n{user_prompt}\n"));
        msg
    }
}

impl AgentPort for RealHttpProvider {
    fn name(&self) -> &str {
        "real-http-openai-sse"
    }

    fn propose(
        &self,
        job_id: &str,
        ctx: &ContextSnapshot,
        user_prompt: &str,
        cancel: &CancelToken,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderReply, AgentError> {
        if cancel.is_cancelled() {
            return Ok(ProviderReply::Cancelled);
        }

        let url = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        let body = serde_json::json!({
            "model": self.config.model,
            "stream": true,
            "temperature": 0.2,
            "messages": [
                { "role": "system", "content": Self::build_system_prompt_for(ctx) },
                { "role": "user", "content": Self::build_user_prompt(ctx, user_prompt) }
            ]
        });

        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(self.config.timeout_secs))
            .build();

        let resp = agent
            .post(&url)
            .set(
                "Authorization",
                &format!("Bearer {}", self.config.api_key.expose()),
            )
            .set("Content-Type", "application/json")
            .send_json(body)
            .map_err(|e| {
                let detail = match e {
                    ureq::Error::Status(code, resp) => {
                        let body = resp.into_string().unwrap_or_default();
                        format!(
                            "HTTP status {code} from `{url}` (model=`{}`): {body}",
                            self.config.model
                        )
                    }
                    other => format!("HTTP request to `{url}` failed: {other}"),
                };
                AgentError::ProviderError(redact_secrets(&detail, &[&self.config.api_key]))
            })?;

        on_event(StreamEvent::MessageStart {
            id: job_id.to_string(),
            model: self.config.model.clone(),
        });

        let reader = BufReader::new(resp.into_reader());
        let mut accumulated = String::new();
        for line_res in reader.lines() {
            if cancel.is_cancelled() {
                return Ok(ProviderReply::Cancelled);
            }
            let line = line_res.map_err(|e| {
                AgentError::ProviderError(redact_secrets(
                    &format!("stream read error: {e}"),
                    &[&self.config.api_key],
                ))
            })?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Some(data) = trimmed.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                on_event(StreamEvent::MessageStop);
                break;
            }
            if let Ok(chunk) = serde_json::from_str::<serde_json::Value>(data) {
                if let Some(thinking) = chunk
                    .pointer("/choices/0/delta/reasoning_content")
                    .and_then(|v| v.as_str())
                {
                    if !thinking.is_empty() {
                        on_event(StreamEvent::ContentBlockDelta {
                            index: 0,
                            delta: ContentBlockDelta::ThinkingDelta {
                                thinking: thinking.to_string(),
                            },
                        });
                    }
                }
                if let Some(text) = chunk
                    .pointer("/choices/0/delta/content")
                    .and_then(|v| v.as_str())
                {
                    accumulated.push_str(text);
                    on_event(StreamEvent::ContentBlockDelta {
                        index: 0,
                        delta: ContentBlockDelta::TextDelta {
                            text: text.to_string(),
                        },
                    });
                }
                if let Some(reason) = chunk
                    .pointer("/choices/0/finish_reason")
                    .and_then(|v| v.as_str())
                {
                    on_event(StreamEvent::MessageDelta {
                        stop_reason: Some(reason.to_string()),
                    });
                }
            }
        }

        if cancel.is_cancelled() {
            return Ok(ProviderReply::Cancelled);
        }

        parse_model_json_reply(job_id, ctx, &accumulated)
    }
}

#[derive(Deserialize)]
struct ModelJsonResponse {
    #[serde(default)]
    explanation: String,
    #[serde(default)]
    clarify: Option<ModelClarify>,
    #[serde(default)]
    edits: Vec<ModelEdit>,
    #[serde(default)]
    requested_tools: Vec<String>,
    #[serde(default)]
    requested_grants: Vec<String>,
}

#[derive(Deserialize)]
struct ModelClarify {
    prompt: String,
    #[serde(default)]
    options: Vec<String>,
}

#[derive(Deserialize)]
struct ModelEdit {
    rel_path: String,
    #[serde(default = "default_modify")]
    kind: String,
    new_content: String,
}

fn default_modify() -> String {
    "Modify".into()
}

pub fn extract_json_object(raw: &str) -> Option<&str> {
    let mut trimmed = raw.trim();
    if trimmed.starts_with("```") {
        if let Some(newline_pos) = trimmed.find('\n') {
            trimmed = &trimmed[newline_pos + 1..];
        }
        if let Some(fence_end) = trimmed.rfind("```") {
            trimmed = &trimmed[..fence_end];
        }
        trimmed = trimmed.trim();
    }
    if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            if end >= start {
                return Some(&trimmed[start..=end]);
            }
        }
    }
    None
}

const APP_SYSTEM_PROMPT: &str = r#"You are AutoForge V2, a precise Auto Language (.at) & AutoUI application builder.
Return ONLY a single JSON object (no prose outside JSON) matching this schema:
{
  "explanation": "short summary of changes",
  "clarify": null,
  "edits": [
    {
      "rel_path": "src/front/app.at",
      "kind": "Modify",
      "new_content": "...complete valid .at or .json file content..."
    }
  ]
}

CRITICAL Auto Language (.at) & Wave 4 AutoUI rules you MUST follow:
1. UI components use `widget App { msg { ... } model { var ... } view { ... } on { ... } }`, optionally prefixed with a theme directive comment such as `// @theme Solarized dark` (families: `stella`, `Auto`, `Solarized`, `scaffold`, `zinc`; modes: `dark`, `light`).
2. `view { ... }` supports:
   - Containers: `col { ... }`, `row { ... }`, `card { ... }`, `scrollable { ... }`, `tabs { options: "tasks|settings" page "Tasks" { id: "tasks" ... } }`, `list { source: "todos" }`, plus `style: "gap-3 p-3 text-lg text-primary"` and conditional visibility `when: "compact_mode == true"` inside any text/card/control.
   - Controls: `text "..."`, `image "Logo" { src: "assets/logo.png" }`, `input "Placeholder..." { bind: "new_task" on_submit: "@list:add:todos:new_task:new_tag" }` or `{ value: .draft }`, `button "Add" { onclick: "@list:add:todos:new_task:new_tag" }` or `{ onclick: .MyMsg }`, `checkbox "Label" { bind: "compact_mode" }`, `switch "Label" { bind: "notify_enabled" }`, `select "Filter" { bind: "filter" options: "All|Active|Done" }`, `slider "Font" { bind: "font_scale" min: 12 max: 24 }`, `progress "Done" { bind: "@todos.ratio" min: 0 max: 1 }` or `{ bind: "@timer.pomodoro.ratio" min: 0 max: 1 }`.
3. Declarative App actions (`onclick:` / `on_submit:`): `@page:<id>`, `@list:add:<list>:<input_key>[:<tag_kv>]`, `@list:toggle:<list>:<id>`, `@list:delete:<list>:<id>`, `@list:cycle_tag:<list>:<id>`, `@list:clear_done:<list>`, `@timer:start:<id>[:<secs>]`, `@timer:pause:<id>`, `@timer:reset:<id>[:<secs>]`, `@kv:set:<key>=<val>`, `@kv:inc:<key>:<delta>`, `@kv:toggle:<key>` (`kv.search` & `kv.tag_filter` live-filter `list { source: "todos" }`).
4. STRING INTERPOLATION GUARDRAIL (strict compiler rule):
   - Use plain double-quoted strings with `#{kv.<key>}`, `#{<list>.done|total|pct}`, or `#{timer.<id>.mmss|state|completed|pct}` for runtime `app_data.json` interpolation (e.g. `text "Focus #{timer.pomodoro.mmss} · Sessions #{kv.sessions_done}"`).
   - ONLY use backtick template strings `` `${.field}` `` for scalar fields declared directly in `model { var ... }` (e.g. `var title str = "..."`). Never put `${foo}` without a declared `.field`!
5. Every `onclick: .MsgName` or `on { .MsgName -> { ... } }` MUST declare `MsgName` in `msg { ... }`. Handler `on { ... }` supports scalar `str`, `int`, `bool` fields with `.field` syntax and nested `if` blocks (do NOT use `List`, arrays, `&&`, or `||` in `on`).
6. You may also update or create `"app_data.json"` (`{"schema":"forge.app_data.v1","kv":{...},"lists":{"todos":[{"id":"1","title":"...","done":false,"tag":"Task"}]}}`) in `edits`.
7. `kind` must be `"Modify"` or `"Create"`. Always return complete file contents, preserving existing handlers/controls unless asked to remove them."#;

const SCENE2D_SYSTEM_PROMPT: &str = r#"You are AutoForge V2, a precise Auto Language (.at) 2D Game (`Scene2D`) builder.
Return ONLY a single JSON object (no prose outside JSON) matching this schema:
{
  "explanation": "short summary of changes",
  "clarify": null,
  "edits": [
    {
      "rel_path": "src/front/app.at",
      "kind": "Modify",
      "new_content": "...complete valid .at or .json file content..."
    }
  ]
}

CRITICAL `Scene2D` & Wave 4 2D asset rules:
1. A 2D game module defines a `node <Name> { ... view-2d { ... } }` (e.g. `src/front/app.at` or `src/main.at`), optionally importing `use resources: atlas, idle_south` and `use target: Lantern`.
2. Inside `view-2d { ... }`:
   - Ground/walls/props/player use `shape2d <id> { kind: quad position: (x, y) size: (w, h) visible: true layer: render-only }` (omit `layer: render-only` for solid obstacles or actors; player can reference `image: atlas` `frame: idle_south`).
   - Interactive node instances use `<NodeType> <instance_id> { position: (x, y) size: (w, h) }`.
   - Use pixel coordinates aligned cleanly to a `32.0` grid (e.g. `position: (64.0, 96.0)`, `size: (32.0, 32.0)`).
3. Inside `on Life.Tick { ... }`: use valid Auto typed `let` declarations (`let ix f32 = input.x()`, `let px f32 = row.world(1, 0)`), `query2d.sweep`, `row.place`, `render2d.spawn`/`frame`. Avoid unsupported operators (`&&`, `||`) and preserve helper signatures when updating an existing `Scene2D` module.
4. You may also emit or refine `assets/maps/default.tilemap.json` (`schema: "autoforge.tilemap.v1"`), `assets/fx/default.fx2d.json` (`schema: "forge.fx2d.v1"`), and `assets/gameplay/default.gameplay2d.json` (`schema: "forge.gameplay2d.v1"`, collectibles/hazards/portal/title) in `edits` when asked to customize terrain, lighting, particles, or dungeon objectives.
5. `kind` must be `"Modify"` or `"Create"`. Always return complete file contents."#;

const VIEW3D_SYSTEM_PROMPT: &str = r#"You are AutoForge V2, a precise Auto Language (.at) 3D Scene (`view-3d`) & 3D Gameplay builder.
Return ONLY a single JSON object (no prose outside JSON) matching this schema:
{
  "explanation": "short summary of changes",
  "clarify": null,
  "edits": [
    {
      "rel_path": "src/front/app.at",
      "kind": "Modify",
      "new_content": "...complete valid .at or .json file content..."
    }
  ]
}

CRITICAL `view-3d` & Wave 5 3D gameplay rules:
1. Entry source (`src/front/app.at` or `src/main.at`) defines `node <SceneName> { view-3d { ... } }` containing:
   - `camera3d cam { eye: (x, y, z) target: (x, y, z) fov: 48.0 }`
   - `hemisphereLight hemi { sky_color: (r, g, b) ground_color: (r, g, b) energy: 0.85 }`
   - `directionalLight sun { direction: (x, y, z) color: (r, g, b) energy: 1.9 }`
   - `pointLight shrine_glow { position: (x, y, z) color: (r, g, b) energy: 4.0 distance: 16.0 decay: 2.0 }`
   - `primitive3d <id> { kind: "box"|"cylinder"|"sphere" ... position: (x, y, z) scale: (1.0, 1.0, 1.0) color: (r, g, b) pickable: true|false }`
     * For `"box"`: specify `width`, `height`, `depth`.
     * For `"cylinder"`: specify `radius_top`, `radius_bottom`, `height`.
     * For `"sphere"`: specify `radius`.
2. Ground & platform safety rules:
   - Keep a wide walkable ground slab near `y: -0.3` with `height: 0.6`, `pickable: false`.
   - Keep jumpable step platforms stacked cleanly (`<= 1.2` vertical delta between steps) and avoid blocking `spawn_pos` (`[0.0, 0.02, 4.2]`).
   - Do NOT invent `msg`/`model`/`on` fields unless already present and referenced cleanly; keep static `view-3d` geometry + lights valid.
3. You may also create or update `assets/gameplay/default.gameplay3d.json` (`schema: "forge.gameplay3d.v1"`) with fields:
   - `title`, `objective`, `max_hp`, `spawn_pos: [x, y, z]`, `atmosphere: "day" | "dusk" | "night"`,
   - `collectibles: [{ "id": "...", "kind": "crystal"|"relic"|"key"|"energy_orb", "pos": [x, y, z], "radius": 1.15, "points": 250 }]`,
   - `hazards: [{ "id": "...", "name": "...", "start_pos": [x, y, z], "end_pos": [x, y, z], "speed": 2.2, "radius": 0.82, "damage": 1 }]`,
   - `checkpoints: [{ "id": "...", "pos": [x, y, z], "radius": 1.35 }]`,
   - `goal_beacon: { "id": "sky_beacon", "pos": [x, y, z], "radius": 1.55, "requires_all_collectibles": true }`.
4. `kind` must be `"Modify"` or `"Create"`. Always return complete file contents, preserve existing platforms/lights unless asked to replace them, and avoid unsupported `&&`/`||`."#;

fn parse_model_json_reply(
    job_id: &str,
    ctx: &ContextSnapshot,
    raw: &str,
) -> Result<ProviderReply, AgentError> {
    let json_slice = extract_json_object(raw).ok_or_else(|| {
        AgentError::ProviderError(format!(
            "model output did not contain a JSON object: {}",
            raw.chars().take(200).collect::<String>()
        ))
    })?;

    let parsed: ModelJsonResponse = serde_json::from_str(json_slice).map_err(|e| {
        AgentError::ProviderError(format!(
            "failed to parse model JSON proposal: {e}; snippet: {}",
            json_slice.chars().take(200).collect::<String>()
        ))
    })?;

    if let Some(clarify) = parsed.clarify {
        return Ok(ProviderReply::Clarify(ClarificationQuestion {
            question_id: format!("q-{job_id}"),
            prompt: clarify.prompt,
            options: clarify.options,
            affected_keys: vec![],
            base_revision: ctx.base_revision.clone(),
            context_hash: ctx.context_hash.clone(),
        }));
    }

    let edits = parsed
        .edits
        .into_iter()
        .map(|e| ProposalFilePatch {
            rel_path: e.rel_path,
            kind: if e.kind.eq_ignore_ascii_case("Create") {
                FileEditKind::Create
            } else {
                FileEditKind::Modify
            },
            new_content: e.new_content,
        })
        .collect();

    Ok(ProviderReply::Proposed(Proposal {
        job_id: job_id.to_string(),
        base_revision: ctx.base_revision.clone(),
        context_hash: ctx.context_hash.clone(),
        scope: ctx.scope.clone(),
        edits,
        assets: Vec::<ProposalAssetDecl>::new(),
        explanation: parsed.explanation,
        requested_tools: parsed.requested_tools,
        requested_grants: parsed.requested_grants,
    }))
}

pub type ReplayHook = Box<
    dyn Fn(&str, &ContextSnapshot, &CancelToken) -> Result<ProviderReply, AgentError> + Send + Sync,
>;

#[cfg(test)]
#[test]
fn plan043_unicode_errors_and_private_live_data() {
    let dir = tempfile::tempdir().unwrap();
    let project = forge_project::ForgeProject::open(dir.path()).unwrap();
    let mut ctx = ContextSnapshot::build(
        &project.revision.project_id,
        project.revision.clone(),
        "r",
        "app",
        None,
        crate::TargetScope::ProjectWide { confirmed: true },
        &project.source_files,
        vec![],
        vec![],
    );
    ctx.authorized_files
        .insert("app_data.json".into(), "private-value".into());
    assert!(!RealHttpProvider::build_user_prompt(&ctx, "fix").contains("private-value"));
    let long = "模型输出异常".repeat(80);
    for invalid in [long.clone(), format!("{{{long}}}")] {
        assert!(matches!(
            parse_model_json_reply("r", &ctx, &invalid),
            Err(AgentError::ProviderError(_))
        ));
    }
    assert!(matches!(
        parse_model_json_reply("r", &ctx, r#"{"explanation":"修复","edits":[]}"#),
        Ok(ProviderReply::Proposed(_))
    ));
}

pub enum ReplayStep {
    Reply(Box<ProviderReply>),
    Error(String),
    Dynamic(ReplayHook),
}

pub struct ReplayProvider {
    steps: Mutex<VecDeque<ReplayStep>>,
    pub recorded_context_hashes: Mutex<Vec<String>>,
    pub recorded_prompts: Mutex<Vec<String>>,
}

impl ReplayProvider {
    pub fn new(steps: Vec<ReplayStep>) -> Self {
        Self {
            steps: Mutex::new(VecDeque::from(steps)),
            recorded_context_hashes: Mutex::new(Vec::new()),
            recorded_prompts: Mutex::new(Vec::new()),
        }
    }
}

impl AgentPort for ReplayProvider {
    fn name(&self) -> &str {
        "replay-test-provider"
    }

    fn propose(
        &self,
        job_id: &str,
        ctx: &ContextSnapshot,
        user_prompt: &str,
        cancel: &CancelToken,
        on_event: &mut dyn FnMut(StreamEvent),
    ) -> Result<ProviderReply, AgentError> {
        self.recorded_context_hashes
            .lock()
            .unwrap()
            .push(ctx.context_hash.clone());
        self.recorded_prompts
            .lock()
            .unwrap()
            .push(user_prompt.to_string());

        if cancel.is_cancelled() {
            return Ok(ProviderReply::Cancelled);
        }

        on_event(StreamEvent::MessageStart {
            id: job_id.to_string(),
            model: "replay-deterministic".into(),
        });

        let step =
            self.steps.lock().unwrap().pop_front().ok_or_else(|| {
                AgentError::ProviderError("replay provider queue exhausted".into())
            })?;

        let reply = match step {
            ReplayStep::Reply(r) => *r,
            ReplayStep::Error(msg) => {
                on_event(StreamEvent::Error {
                    message: msg.clone(),
                });
                return Err(AgentError::ProviderError(msg));
            }
            ReplayStep::Dynamic(hook) => hook(job_id, ctx, cancel)?,
        };

        if cancel.is_cancelled() {
            return Ok(ProviderReply::Cancelled);
        }

        on_event(StreamEvent::ContentBlockDelta {
            index: 0,
            delta: ContentBlockDelta::InputJsonDelta {
                partial_json: "{\"status\":\"ok\"}".into(),
            },
        });
        on_event(StreamEvent::MessageStop);

        Ok(reply)
    }
}
