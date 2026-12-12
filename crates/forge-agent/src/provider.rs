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
                timeout_secs: 90,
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
            timeout_secs: 90,
        })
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

    fn build_system_prompt() -> &'static str {
        r#"You are AutoForge V2, a precise Auto Language (.at) code editor.
Return ONLY a single JSON object (no extra prose outside JSON) with this exact schema:
{
  "explanation": "short summary of changes",
  "clarify": null,
  "edits": [
    {
      "rel_path": "src/front/app.at",
      "kind": "Modify",
      "new_content": "...full valid .at file content..."
    }
  ]
}

CRITICAL Auto Language (.at) syntax rules you MUST follow:
1. A UI component uses:
   widget App {
       msg { Inc, Dec, Reset }
       model {
           var count int = 0
       }
       view {
           col {
               text `Counter: ${.count}`
               row {
                   button "-" { onclick: .Dec }
                   button "Reset" { onclick: .Reset }
                   button "+" { onclick: .Inc }
               }
           }
       }
       on {
           .Inc -> { .count += 1 }
           .Dec -> { .count -= 1 }
           .Reset -> { .count = 0 }
       }
   }
2. Every message variant referenced in `onclick: .MsgName` or `on { .MsgName -> { ... } }` MUST be declared in `msg { ... }`.
3. Every model field read or mutated inside `on` or `view` MUST use `.field` syntax (e.g. `.count += 2`, `${.count}`) and be declared in `model { var ... }`.
4. `kind` must be `"Modify"` or `"Create"`. `new_content` must be the complete updated `.at` source file, preserving existing comments and existing buttons/handlers unless asked to remove them.
5. Never request external files, network access, or unauthorized tools.
6. Handler conditionals use `if .flag { ... } else { ... }` or `if .count > 0 { ... }` (only scalar `str`, `int`, `bool` fields; do not use `List`, arrays, `&&`, or `||`—use nested `if` statements instead)."#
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
                { "role": "system", "content": Self::build_system_prompt() },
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
    let trimmed = raw.trim();
    if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            if end >= start {
                return Some(&trimmed[start..=end]);
            }
        }
    }
    None
}

fn parse_model_json_reply(
    job_id: &str,
    ctx: &ContextSnapshot,
    raw: &str,
) -> Result<ProviderReply, AgentError> {
    let json_slice = extract_json_object(raw).ok_or_else(|| {
        AgentError::ProviderError(format!(
            "model output did not contain a JSON object: {}",
            &raw[..raw.len().min(200)]
        ))
    })?;

    let parsed: ModelJsonResponse = serde_json::from_str(json_slice).map_err(|e| {
        AgentError::ProviderError(format!(
            "failed to parse model JSON proposal: {e}; snippet: {}",
            &json_slice[..json_slice.len().min(200)]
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
