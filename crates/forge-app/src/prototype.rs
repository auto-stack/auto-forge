use crate::mode::InteractionMode;
use crate::session::{ForgeAppError, ForgeAppSession};
use ace_av::age_component::ComponentFieldValue;
use forge_agent::policy::{validate_proposal, ProposalPolicy};
use forge_agent::protocol::{AgentError, ContextSnapshot, Proposal, TargetScope};
use forge_agent::provider::{AgentPort, CancelToken, ProviderReply};
use forge_project::auth::is_reparse_or_symlink;
use forge_project::model::{sha256_hex, DEFAULT_SCHEMA_ID};
use forge_project::{
    check_path_within_root, Changeset, FileEditKind, ForgeProject, ProjectError, ProjectRevision,
    PublishFault, SourceIndex, SourceKey,
};
use forge_runtime::preview::OwnerRegistry;
use forge_runtime::{
    CreationSlotRef, LanguagePort, Observation, PreviewGrants, PreviewRequest, PreviewSession,
    RuntimeError, SourceDiagnostic, ViewportTransform,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::Instant;
use thiserror::Error;

const ALLOWED_TEMPLATE_LICENSES: &[&str] = &["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PrototypeKind {
    App,
    Game2D,
    Game3D,
}

impl PrototypeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            PrototypeKind::App => "app",
            PrototypeKind::Game2D => "game-2d",
            PrototypeKind::Game3D => "game-3d",
        }
    }

    pub fn entry_slot(&self, project_id: &str) -> Option<CreationSlotRef> {
        match self {
            PrototypeKind::App => None,
            PrototypeKind::Game2D | PrototypeKind::Game3D => Some(CreationSlotRef {
                owner_key: SourceKey::new(
                    project_id,
                    "app",
                    "App",
                    vec![],
                    vec!["on".into(), "EnterGame".into()],
                ),
                action: "EnterGame".into(),
                target_kind: self.as_str().into(),
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateSpec {
    pub id: String,
    pub kind: PrototypeKind,
    pub license: String,
    pub files: BTreeMap<String, String>,
    pub assets: BTreeMap<String, Vec<u8>>,
    pub content_sha256: String,
}

impl TemplateSpec {
    pub fn compute_sha256(
        files: &BTreeMap<String, String>,
        assets: &BTreeMap<String, Vec<u8>>,
    ) -> String {
        let mut h = Sha256::new();
        for (k, v) in files {
            h.update(b"F:");
            h.update(k.as_bytes());
            h.update(b":");
            h.update(sha256_hex(v.as_bytes()).as_bytes());
            h.update(b"\n");
        }
        for (k, v) in assets {
            h.update(b"A:");
            h.update(k.as_bytes());
            h.update(b":");
            h.update(sha256_hex(v).as_bytes());
            h.update(b"\n");
        }
        hex::encode(h.finalize())
    }
}

mod hex {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    pub fn encode(bytes: impl AsRef<[u8]>) -> String {
        let bytes = bytes.as_ref();
        let mut out = String::with_capacity(bytes.len() * 2);
        for &b in bytes {
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0f) as usize] as char);
        }
        out
    }
}

#[derive(Clone, Debug, Default)]
pub struct TemplateRegistry {
    templates: BTreeMap<String, TemplateSpec>,
}

impl TemplateRegistry {
    pub fn with_builtins() -> Self {
        let mut reg = Self::default();
        for spec in [
            builtin_app_template(),
            builtin_app_workbench_template(),
            builtin_game_2d_template(),
            builtin_game_2d_adventure_template(),
            builtin_game_3d_template(),
            builtin_game_3d_adventure_template(),
        ] {
            reg.templates.insert(spec.id.clone(), spec);
        }
        reg
    }

    pub fn register(&mut self, spec: TemplateSpec) {
        self.templates.insert(spec.id.clone(), spec);
    }

    pub fn get(&self, id: &str) -> Option<&TemplateSpec> {
        self.templates.get(id)
    }

    pub fn default_id_for(kind: PrototypeKind) -> &'static str {
        match kind {
            PrototypeKind::App => "app-notes-mit",
            PrototypeKind::Game2D => "game-2d-home-mit",
            PrototypeKind::Game3D => "game-3d-home-mit",
        }
    }

    /// Production-grade starter template ID used by the Desktop Launcher UI.
    pub fn launcher_default_id_for(kind: PrototypeKind) -> &'static str {
        match kind {
            PrototypeKind::App => "app-workbench-mit",
            PrototypeKind::Game2D => "game-2d-adventure-mit",
            PrototypeKind::Game3D => "game-3d-adventure-mit",
        }
    }

    pub fn verify_template(&self, id: &str) -> Result<TemplateSpec, PrototypeError> {
        let spec = self
            .templates
            .get(id)
            .ok_or_else(|| PrototypeError::TemplateNotFound(id.to_string()))?
            .clone();

        let lic = spec.license.trim();
        if lic.is_empty() || !ALLOWED_TEMPLATE_LICENSES.contains(&lic) {
            return Err(PrototypeError::TemplateLicenseMissing {
                template_id: spec.id,
                license: spec.license,
            });
        }

        let actual_sha = TemplateSpec::compute_sha256(&spec.files, &spec.assets);
        if actual_sha != spec.content_sha256 {
            return Err(PrototypeError::TemplateHashMismatch {
                template_id: spec.id,
                expected: spec.content_sha256,
                actual: actual_sha,
            });
        }

        LanguagePort::verify_project(&spec.files).map_err(|diags| {
            let msg = diags
                .into_iter()
                .map(|d| format!("{}: {}", d.code, d.message))
                .collect::<Vec<_>>()
                .join("; ");
            PrototypeError::TemplateInvalid {
                template_id: spec.id.clone(),
                reason: msg,
            }
        })?;

        Ok(spec)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreationRequest {
    pub request_id: String,
    pub kind: PrototypeKind,
    pub prompt_draft: String,
    pub target_root: PathBuf,
    pub authorized_workspace_root: PathBuf,
    pub template_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrototypeMetrics {
    pub request_id: String,
    pub device: String,
    pub model: String,
    pub network_mode: String,
    pub cache_state: String,
    pub provider_ms: u64,
    pub compile_ms: u64,
    pub first_interactive_ms: u64,
    pub failure_reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameEntryEvent {
    pub project_id: String,
    pub kind: PrototypeKind,
    pub slot_action: String,
    pub target_kind: String,
    pub revision_seq: u64,
    pub entry_count: i64,
    pub capability_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentProjectEntry {
    pub project_id: String,
    pub kind: PrototypeKind,
    pub title: String,
    pub root: PathBuf,
    pub revision_seq: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct RecentProjectsDisk {
    entries: Vec<RecentProjectEntry>,
}

#[derive(Clone, Debug)]
pub struct RecentProjectsStore {
    store_path: PathBuf,
    entries: Vec<RecentProjectEntry>,
}

impl RecentProjectsStore {
    pub fn open(store_path: impl AsRef<Path>) -> Result<Self, PrototypeError> {
        let store_path = store_path.as_ref().to_path_buf();
        let entries = if store_path.exists() {
            let raw = fs::read_to_string(&store_path).map_err(PrototypeError::Io)?;
            let parsed: RecentProjectsDisk = serde_json::from_str(&raw)?;
            parsed.entries
        } else {
            Vec::new()
        };
        Ok(Self {
            store_path,
            entries,
        })
    }

    pub fn entries(&self) -> &[RecentProjectEntry] {
        &self.entries
    }

    pub fn record(&mut self, entry: RecentProjectEntry) -> Result<(), PrototypeError> {
        let canonical = normalize_target_key(&entry.root);
        self.entries
            .retain(|existing| normalize_target_key(&existing.root) != canonical);
        self.entries.insert(0, entry);
        if let Some(parent) = self.store_path.parent() {
            fs::create_dir_all(parent).map_err(PrototypeError::Io)?;
        }
        let disk = RecentProjectsDisk {
            entries: self.entries.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&disk)?;
        fs::write(&self.store_path, bytes).map_err(PrototypeError::Io)?;
        Ok(())
    }
}

pub struct PrototypeCandidate {
    pub request: CreationRequest,
    pub project_id: String,
    pub template_id: String,
    pub template_sha256: String,
    pub proposal: Proposal,
    pub candidate_files: BTreeMap<String, String>,
    pub candidate_assets: BTreeMap<String, Vec<u8>>,
    pub preview: PreviewSession,
    pub initial_observation: Observation,
    pub metrics: PrototypeMetrics,
    pub creation_slot: Option<CreationSlotRef>,
    pub slot_events: Vec<GameEntryEvent>,
}

#[derive(Debug, Error)]
pub enum PrototypeError {
    #[error("prompt draft must not be empty")]
    EmptyPrompt,

    #[error("target root `{}` is outside authorized workspace `{}`", target.display(), workspace.display())]
    UnauthorizedTarget { target: PathBuf, workspace: PathBuf },

    #[error("target directory `{}` is non-empty or already contains external files", target.display())]
    TargetOccupied { target: PathBuf },

    #[error("target directory `{}` is currently occupied by an active running session", target.display())]
    TargetInUse { target: PathBuf },

    #[error("template `{0}` was not found")]
    TemplateNotFound(String),

    #[error("template `{template_id}` lacks a valid allowlisted license (`{license}`)")]
    TemplateLicenseMissing {
        template_id: String,
        license: String,
    },

    #[error("template `{template_id}` integrity check failed: expected {expected}, got {actual}")]
    TemplateHashMismatch {
        template_id: String,
        expected: String,
        actual: String,
    },

    #[error("template `{template_id}` failed ACE compilation: {reason}")]
    TemplateInvalid { template_id: String, reason: String },

    #[error("prototype request `{0}` was cancelled; draft preserved")]
    RequestCancelled(String),

    #[error("no candidate found for request `{0}`")]
    CandidateNotFound(String),

    #[error("model proposal made no observable change over the template baseline")]
    ProposalNoObservableChange,

    #[error("prototype candidate cannot enter game: project kind `{0:?}` has no game entry slot")]
    NoGameEntrySlot(PrototypeKind),

    #[error("atomic publish failed for `{target}`: {reason}")]
    PublishFailed { target: PathBuf, reason: String },

    #[error(transparent)]
    Agent(#[from] AgentError),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),

    #[error(transparent)]
    Project(#[from] ProjectError),

    #[error(transparent)]
    App(#[from] ForgeAppError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Clone, Debug)]
pub struct PrototypeAsyncPrep {
    pub req: CreationRequest,
    pub ctx: ContextSnapshot,
    pub prompt_for_model: String,
    pub template_id: String,
    pub template_files: BTreeMap<String, String>,
    pub template_assets: BTreeMap<String, Vec<u8>>,
    pub max_repair_attempts: u32,
}

pub struct PrototypeCoordinator {
    pub templates: TemplateRegistry,
    pub policy: ProposalPolicy,
    pub max_repair_attempts: u32,
    pub registry: OwnerRegistry,
    pub active_candidates: BTreeMap<String, PrototypeCandidate>,
    pub cancelled_requests: BTreeSet<String>,
    pub completed_requests: BTreeSet<String>,
    pub running_targets: BTreeSet<PathBuf>,
    pub last_metrics: Option<PrototypeMetrics>,
}

impl Default for PrototypeCoordinator {
    fn default() -> Self {
        Self::new(TemplateRegistry::with_builtins())
    }
}

impl PrototypeCoordinator {
    pub fn new(templates: TemplateRegistry) -> Self {
        Self {
            templates,
            policy: ProposalPolicy::default(),
            max_repair_attempts: 2,
            registry: OwnerRegistry::default(),
            active_candidates: BTreeMap::new(),
            cancelled_requests: BTreeSet::new(),
            completed_requests: BTreeSet::new(),
            running_targets: BTreeSet::new(),
            last_metrics: None,
        }
    }

    pub fn register_running_target(&mut self, root: &Path) {
        self.running_targets.insert(normalize_target_key(root));
    }

    pub fn unregister_running_target(&mut self, root: &Path) {
        self.running_targets.remove(&normalize_target_key(root));
    }

    pub fn cancel_request(&mut self, request_id: &str, cancel: &CancelToken) {
        cancel.cancel();
        self.cancelled_requests.insert(request_id.to_string());
        if let Some(mut cand) = self.active_candidates.remove(request_id) {
            self.running_targets
                .remove(&normalize_target_key(&cand.request.target_root));
            cand.preview.close();
        }
    }

    /// Prepare all `Send` inputs (`ContextSnapshot`, prompt, template check, target check)
    /// so `AgentPort::propose` can execute cleanly on a background worker thread.
    pub fn prepare_prototype_async(
        &mut self,
        req: &CreationRequest,
        cancel: &CancelToken,
    ) -> Result<PrototypeAsyncPrep, PrototypeError> {
        let req_id = req.request_id.clone();
        if self.cancelled_requests.contains(&req_id) || cancel.is_cancelled() {
            self.cancelled_requests.insert(req_id.clone());
            return Err(PrototypeError::RequestCancelled(req_id));
        }
        if req.prompt_draft.trim().is_empty() {
            return Err(PrototypeError::EmptyPrompt);
        }
        self.validate_target_dir(&req.authorized_workspace_root, &req.target_root, true)?;
        let template = self.templates.verify_template(&req.template_id)?;
        if template.kind != req.kind {
            return Err(PrototypeError::TemplateInvalid {
                template_id: template.id,
                reason: format!(
                    "template kind {:?} does not match requested kind {:?}",
                    template.kind, req.kind
                ),
            });
        }
        let entry_rel = primary_entry_rel_path(&template.files);
        let project_id = derive_project_id(&req.target_root);
        let base_rev = baseline_revision(&project_id, &template.files);
        let ctx_files = combine_context_files(&template.files, &template.assets);
        let ctx = ContextSnapshot::build(
            &project_id,
            base_rev,
            &req.request_id,
            entry_rel,
            None,
            TargetScope::EmptyBaseline {
                project_kind: req.kind.as_str().into(),
            },
            &ctx_files,
            Vec::new(),
            Vec::new(),
        );
        let prompt_for_model = build_prototype_model_prompt(
            req.kind,
            &req.template_id,
            &project_id,
            &req.prompt_draft,
        );
        Ok(PrototypeAsyncPrep {
            req: req.clone(),
            ctx,
            prompt_for_model,
            template_id: template.id,
            template_files: template.files,
            template_assets: template.assets,
            max_repair_attempts: self.max_repair_attempts,
        })
    }

    /// Runs `AgentPort::propose` plus bounded `ace-core` compile verification & diagnostic
    /// feedback self-repair off the UI thread so the main window never blocks.
    #[allow(clippy::too_many_arguments)]
    pub fn run_offthread_propose_with_repair(
        prep: &PrototypeAsyncPrep,
        provider: &dyn AgentPort,
        cancel: &CancelToken,
        on_stage: &mut dyn FnMut(String, usize, String),
    ) -> Result<ProviderReply, AgentError> {
        let project_id = prep.ctx.project_id.clone();
        let base_rev = prep.ctx.base_revision.clone();
        let Ok(base_index) = SourceIndex::build(&project_id, base_rev.seq, &prep.template_files)
        else {
            return provider.propose(
                &prep.req.request_id,
                &prep.ctx,
                &prep.prompt_for_model,
                cancel,
                &mut |_| {},
            );
        };
        let policy = ProposalPolicy::default();
        let entry_rel = primary_entry_rel_path(&prep.template_files);
        let ctx_files = combine_context_files(&prep.template_files, &prep.template_assets);
        let mut diagnostics: Vec<SourceDiagnostic> = Vec::new();
        let max_attempts = prep.max_repair_attempts;

        for attempt in 0..=max_attempts {
            if cancel.is_cancelled() {
                return Ok(ProviderReply::Cancelled);
            }
            let stage_prefix = if attempt == 0 {
                format!("Generating {} prototype", prep.req.kind.as_str())
            } else {
                format!("Auto-repairing ({attempt}/{max_attempts})")
            };
            on_stage(stage_prefix.clone(), 0, String::new());

            let ctx = ContextSnapshot::build(
                &project_id,
                base_rev.clone(),
                &prep.req.request_id,
                entry_rel,
                None,
                TargetScope::EmptyBaseline {
                    project_kind: prep.req.kind.as_str().into(),
                },
                &ctx_files,
                diagnostics.clone(),
                Vec::new(),
            );

            let mut stream_chars = 0usize;
            let mut preview_text = String::new();
            let reply_res = provider.propose(
                &prep.req.request_id,
                &ctx,
                &prep.prompt_for_model,
                cancel,
                &mut |ev| {
                    let delta = match &ev {
                        forge_agent::StreamEvent::ContentBlockDelta { delta, .. } => match delta {
                            forge_agent::ContentBlockDelta::TextDelta { text } => text.as_str(),
                            forge_agent::ContentBlockDelta::InputJsonDelta { partial_json } => {
                                partial_json.as_str()
                            }
                            forge_agent::ContentBlockDelta::ThinkingDelta { thinking } => {
                                thinking.as_str()
                            }
                        },
                        _ => "",
                    };
                    if !delta.is_empty() {
                        stream_chars += delta.chars().count();
                        preview_text.push_str(delta);
                        if preview_text.len() > 96 {
                            let mut s = preview_text.len() - 96;
                            while s < preview_text.len() && !preview_text.is_char_boundary(s) {
                                s += 1;
                            }
                            preview_text = format!("...{}", &preview_text[s..]);
                        }
                        let st = if attempt == 0 {
                            format!("Staging trial ({stream_chars} chars)")
                        } else {
                            format!(
                                "Auto-repairing {attempt}/{max_attempts} ({stream_chars} chars)"
                            )
                        };
                        on_stage(st, stream_chars, preview_text.clone());
                    }
                },
            );

            if cancel.is_cancelled() {
                return Ok(ProviderReply::Cancelled);
            }

            let mut prop = match reply_res {
                Ok(ProviderReply::Cancelled) => return Ok(ProviderReply::Cancelled),
                Ok(ProviderReply::Clarify(q)) => return Ok(ProviderReply::Clarify(q)),
                Ok(ProviderReply::Proposed(p)) => p,
                Err(AgentError::ProviderError(msg))
                    if attempt < max_attempts && (msg.contains("JSON") || msg.contains("json")) =>
                {
                    diagnostics = vec![SourceDiagnostic {
                        rel_path: entry_rel.into(),
                        stage: "json".into(),
                        code: "forge.invalid-json".into(),
                        start: 0,
                        end: 0,
                        message: format!(
                            "Return ONLY one valid JSON object matching the schema: {msg}"
                        ),
                    }];
                    continue;
                }
                Err(e) => return Err(e),
            };

            let changeset = match validate_proposal(
                &prep.req.authorized_workspace_root,
                &base_rev,
                &prep.template_files,
                &base_index,
                &ctx,
                &prop,
                &policy,
            ) {
                Ok(cs) => cs,
                Err(e) if attempt < max_attempts => {
                    diagnostics = vec![SourceDiagnostic {
                        rel_path: entry_rel.into(),
                        stage: "policy".into(),
                        code: "forge.policy".into(),
                        start: 0,
                        end: 0,
                        message: e.to_string(),
                    }];
                    continue;
                }
                Err(e) => return Err(e),
            };

            let mut merged_files = prep.template_files.clone();
            apply_changeset_in_memory(&mut merged_files, &changeset);
            if merged_files == prep.template_files
                && changeset.assets.is_empty()
                && attempt < max_attempts
            {
                diagnostics = vec![SourceDiagnostic {
                    rel_path: entry_rel.into(),
                    stage: "proposal".into(),
                    code: "forge.no-change".into(),
                    start: 0,
                    end: 0,
                    message:
                        "Modify visible title, theme, widgets, or scene entities to match the user prompt."
                            .into(),
                }];
                continue;
            }

            on_stage(
                format!("Verifying Auto syntax (attempt {})", attempt + 1),
                stream_chars,
                preview_text.clone(),
            );
            // Only after validation against the actual repair attempt can we
            // transfer the result back to its original, immutable submission.
            prop.context_hash.clone_from(&prep.ctx.context_hash);
            match LanguagePort::verify_project(&merged_files) {
                Ok(_) => return Ok(ProviderReply::Proposed(prop)),
                Err(diags) if attempt < max_attempts => {
                    diagnostics = diags;
                    continue;
                }
                Err(_) => return Ok(ProviderReply::Proposed(prop)),
            }
        }

        unreachable!("loop returns before exhausting")
    }

    /// Finish prototype validation and isolated `PreviewSession` startup on the main thread
    /// using an off-thread `ProviderReply` (with optional fallback provider for repair retries).
    pub fn submit_prototype_from_reply(
        &mut self,
        req: &CreationRequest,
        reply: ProviderReply,
        fallback_provider: &dyn AgentPort,
        cancel: &CancelToken,
    ) -> Result<&PrototypeCandidate, PrototypeError> {
        self.submit_prototype_inner(req, fallback_provider, cancel, Some(reply))
    }

    pub fn submit_prototype(
        &mut self,
        req: &CreationRequest,
        provider: &dyn AgentPort,
        cancel: &CancelToken,
    ) -> Result<&PrototypeCandidate, PrototypeError> {
        self.submit_prototype_inner(req, provider, cancel, None)
    }

    fn submit_prototype_inner(
        &mut self,
        req: &CreationRequest,
        provider: &dyn AgentPort,
        cancel: &CancelToken,
        mut precomputed_first_reply: Option<ProviderReply>,
    ) -> Result<&PrototypeCandidate, PrototypeError> {
        let overall_start = Instant::now();
        let req_id = req.request_id.clone();

        if self.cancelled_requests.contains(&req_id) || cancel.is_cancelled() {
            self.cancelled_requests.insert(req_id.clone());
            return Err(PrototypeError::RequestCancelled(req_id));
        }
        if req.prompt_draft.trim().is_empty() {
            return Err(PrototypeError::EmptyPrompt);
        }

        // First target check: authorized workspace + empty/non-existent + not currently running.
        self.validate_target_dir(&req.authorized_workspace_root, &req.target_root, true)?;

        let template = self.templates.verify_template(&req.template_id)?;
        if template.kind != req.kind {
            return Err(PrototypeError::TemplateInvalid {
                template_id: template.id,
                reason: format!(
                    "template kind {:?} does not match requested kind {:?}",
                    template.kind, req.kind
                ),
            });
        }

        // Baseline observation of the raw template so we can guarantee the real model produced
        // an observable change rather than returning untouched template code.
        let entry_rel = primary_entry_rel_path(&template.files);
        let project_id = derive_project_id(&req.target_root);
        let template_obs = observe_raw_template(&project_id, &template.files, &self.registry)?;

        let base_rev = baseline_revision(&project_id, &template.files);
        let base_index = SourceIndex::build(&project_id, base_rev.seq, &template.files)?;
        let ctx_files = combine_context_files(&template.files, &template.assets);

        let mut diagnostics: Vec<SourceDiagnostic> = Vec::new();
        let mut attempt = 0_u32;
        let mut provider_ms_total = 0_u64;
        let mut compile_ms_total = 0_u64;

        let (proposal, candidate_files, candidate_assets, mut preview, initial_obs) = loop {
            if self.cancelled_requests.contains(&req_id) || cancel.is_cancelled() {
                self.cancelled_requests.insert(req_id.clone());
                return Err(PrototypeError::RequestCancelled(req_id));
            }

            let ctx = ContextSnapshot::build(
                &project_id,
                base_rev.clone(),
                &req.request_id,
                entry_rel,
                None,
                TargetScope::EmptyBaseline {
                    project_kind: req.kind.as_str().into(),
                },
                &ctx_files,
                diagnostics.clone(),
                Vec::new(),
            );

            let prompt_for_model = build_prototype_model_prompt(
                req.kind,
                &req.template_id,
                &project_id,
                &req.prompt_draft,
            );
            let prov_start = Instant::now();
            let reply = if let Some(precomputed) = precomputed_first_reply.take() {
                precomputed
            } else {
                let mut events = Vec::new();
                provider.propose(&req_id, &ctx, &prompt_for_model, cancel, &mut |evt| {
                    events.push(evt)
                })?
            };
            provider_ms_total += prov_start.elapsed().as_millis() as u64;

            // Crucial late-cancel gate: if user cancelled while the provider was in-flight,
            // drop any late completion immediately without creating directories or previews.
            if self.cancelled_requests.contains(&req_id) || cancel.is_cancelled() {
                self.cancelled_requests.insert(req_id.clone());
                return Err(PrototypeError::RequestCancelled(req_id));
            }

            let prop = match reply {
                ProviderReply::Cancelled => {
                    self.cancelled_requests.insert(req_id.clone());
                    return Err(PrototypeError::RequestCancelled(req_id));
                }
                ProviderReply::Clarify(q) => {
                    return Err(PrototypeError::Agent(AgentError::ClarificationRequired(
                        q.prompt,
                    )));
                }
                ProviderReply::Proposed(p) => p,
            };

            let changeset = validate_proposal(
                &req.authorized_workspace_root,
                &base_rev,
                &template.files,
                &base_index,
                &ctx,
                &prop,
                &self.policy,
            )?;

            let mut merged_files = template.files.clone();
            apply_changeset_in_memory(&mut merged_files, &changeset);
            let mut merged_assets = template.assets.clone();
            for a in &changeset.assets {
                merged_assets.insert(a.rel_path.clone(), a.new_bytes.clone());
            }

            if merged_files == template.files && merged_assets == template.assets {
                if attempt < self.max_repair_attempts {
                    attempt += 1;
                    diagnostics = vec![SourceDiagnostic {
                        rel_path: entry_rel.into(),
                        stage: "proposal".into(),
                        code: "forge.no-change".into(),
                        start: 0,
                        end: 0,
                        message:
                            "Modify `title`, `theme`, and visible labels to match the user prompt."
                                .into(),
                    }];
                    continue;
                }
                return Err(PrototypeError::ProposalNoObservableChange);
            }

            let comp_start = Instant::now();
            let verify_res = LanguagePort::verify_project(&merged_files);
            compile_ms_total += comp_start.elapsed().as_millis() as u64;

            match verify_res {
                Ok(_) => {
                    let preview_start = Instant::now();
                    let mut session = PreviewSession::start(
                        PreviewRequest {
                            project_id: project_id.clone(),
                            revision_seq: 1,
                            candidate_files: merged_files.clone(),
                            candidate_assets: merged_assets.clone(),
                            grants: PreviewGrants::default_minimal(),
                            viewport: ViewportTransform::default(),
                        },
                        Some(self.registry.clone()),
                    )?;
                    let obs = session.observe()?;
                    let _preview_elapsed = preview_start.elapsed();

                    if obs.texts == template_obs.texts
                        && obs.states == template_obs.states
                        && obs.scene_shapes == template_obs.scene_shapes
                        && obs.framebuffer_hash == template_obs.framebuffer_hash
                        && merged_assets == template.assets
                    {
                        drop_session(session);
                        if attempt < self.max_repair_attempts {
                            attempt += 1;
                            diagnostics = vec![SourceDiagnostic {
                                rel_path: entry_rel.into(),
                                stage: "observe".into(),
                                code: "forge.unobservable-change".into(),
                                start: 0,
                                end: 0,
                                message: "Visible title/theme/text in view/model did not change compared to baseline template.".into(),
                            }];
                            continue;
                        }
                        return Err(PrototypeError::ProposalNoObservableChange);
                    }

                    break (prop, merged_files, merged_assets, session, obs);
                }
                Err(diags) => {
                    if attempt < self.max_repair_attempts {
                        attempt += 1;
                        diagnostics = diags;
                        continue;
                    }
                    let msg = diags
                        .iter()
                        .map(|d| format!("{}: {}", d.code, d.message))
                        .collect::<Vec<_>>()
                        .join("; ");
                    return Err(PrototypeError::Runtime(RuntimeError::Execution(msg)));
                }
            }
        };

        // Never count a loading frame; interactive timing is measured only once the real AV
        // PreviewSession produced its first valid Observation frame.
        let first_interactive_ms = (overall_start.elapsed().as_millis() as u64).max(1);
        let metrics = PrototypeMetrics {
            request_id: req_id.clone(),
            device: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
            model: provider.name().to_string(),
            network_mode: if provider.name().contains("http") {
                "live-https-sse".into()
            } else {
                "replay-or-local".into()
            },
            cache_state: "warm-deps".into(),
            provider_ms: provider_ms_total,
            compile_ms: compile_ms_total,
            first_interactive_ms,
            failure_reason: None,
        };
        self.last_metrics = Some(metrics.clone());

        // Double check right before registering candidate (if cancel raced right after preview start).
        if self.cancelled_requests.contains(&req_id) || cancel.is_cancelled() {
            preview.close();
            self.cancelled_requests.insert(req_id.clone());
            return Err(PrototypeError::RequestCancelled(req_id));
        }

        let creation_slot = req.kind.entry_slot(&project_id);
        let candidate = PrototypeCandidate {
            request: req.clone(),
            project_id,
            template_id: template.id,
            template_sha256: template.content_sha256,
            proposal,
            candidate_files,
            candidate_assets,
            preview,
            initial_observation: initial_obs,
            metrics,
            creation_slot,
            slot_events: Vec::new(),
        };

        self.running_targets
            .insert(normalize_target_key(&req.target_root));
        self.active_candidates.insert(req_id.clone(), candidate);
        Ok(self
            .active_candidates
            .get(&req_id)
            .expect("just inserted candidate"))
    }

    pub fn dispatch_candidate_event(
        &mut self,
        request_id: &str,
        msg: &str,
        args: &[ComponentFieldValue],
    ) -> Result<Observation, PrototypeError> {
        let cand = self
            .active_candidates
            .get_mut(request_id)
            .ok_or_else(|| PrototypeError::CandidateNotFound(request_id.to_string()))?;
        Ok(cand.preview.dispatch_event(msg, args)?)
    }

    pub fn trigger_enter_game(
        &mut self,
        request_id: &str,
    ) -> Result<GameEntryEvent, PrototypeError> {
        let cand = self
            .active_candidates
            .get_mut(request_id)
            .ok_or_else(|| PrototypeError::CandidateNotFound(request_id.to_string()))?;
        let slot = cand
            .creation_slot
            .clone()
            .ok_or(PrototypeError::NoGameEntrySlot(cand.request.kind))?;

        let obs = if cand.preview.profile == forge_runtime::ProjectProfileKind::Scene2D {
            let _ = cand.preview.dispatch_event("RouteTouch", &[]);
            cand.preview.observe()?
        } else if cand.preview.profile == forge_runtime::ProjectProfileKind::View3d {
            cand.preview.observe()?
        } else {
            cand.preview.dispatch_event("EnterGame", &[])?
        };
        let entry_count = if matches!(
            cand.preview.profile,
            forge_runtime::ProjectProfileKind::Scene2D | forge_runtime::ProjectProfileKind::View3d
        ) {
            cand.slot_events.len() as i64 + 1
        } else {
            obs.states
                .get("entry_count")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(1)
        };
        let capability_status = if cand.preview.profile
            == forge_runtime::ProjectProfileKind::Scene2D
        {
            format!("2D Scene live ({} shapes)", obs.scene_shapes.len())
        } else if cand.preview.profile == forge_runtime::ProjectProfileKind::View3d {
            let doc = cand
                .candidate_assets
                .get(forge_runtime::DEFAULT_GAMEPLAY3D_REL)
                .and_then(|b| serde_json::from_slice::<forge_runtime::ForgeGameplay3dDoc>(b).ok())
                .unwrap_or_else(forge_runtime::ForgeGameplay3dDoc::skybeacon_preset);
            let spawn = doc.spawn_pos;
            let mut rt = forge_runtime::Gameplay3dRuntime::from_doc(doc);
            let _ = rt.step(0.05, spawn);
            let prims = obs
                .states
                .get("primitives")
                .map(String::as_str)
                .unwrap_or("0");
            let crystals = rt.doc.collectibles.len();
            let atmo = rt.doc.atmosphere.label();
            format!("3D Scene live ({prims} primitives, {crystals} crystals, {atmo})")
        } else {
            obs.states
                .get("capability_status")
                .cloned()
                .unwrap_or_else(|| format!("Slot {} pending 006", slot.target_kind))
        };

        let event = GameEntryEvent {
            project_id: cand.project_id.clone(),
            kind: cand.request.kind,
            slot_action: if cand.preview.profile == forge_runtime::ProjectProfileKind::Scene2D {
                "RouteTouch".into()
            } else if cand.preview.profile == forge_runtime::ProjectProfileKind::View3d {
                "Step3dTrial".into()
            } else {
                slot.action
            },
            target_kind: slot.target_kind,
            revision_seq: obs.revision_seq,
            entry_count,
            capability_status,
        };
        cand.slot_events.push(event.clone());
        Ok(event)
    }

    pub fn accept_prototype(
        &mut self,
        request_id: &str,
        fault: Option<PublishFault>,
        recents: &mut RecentProjectsStore,
    ) -> Result<ForgeAppSession, PrototypeError> {
        if self.cancelled_requests.contains(request_id) {
            return Err(PrototypeError::RequestCancelled(request_id.to_string()));
        }
        if self.completed_requests.contains(request_id) {
            return Err(PrototypeError::TargetInUse {
                target: PathBuf::from(request_id),
            });
        }

        let cand = self
            .active_candidates
            .get(request_id)
            .ok_or_else(|| PrototypeError::CandidateNotFound(request_id.to_string()))?;
        let ws_root = cand.request.authorized_workspace_root.clone();
        let target_root = cand.request.target_root.clone();
        let project_id = cand.project_id.clone();
        let kind = cand.request.kind;
        let candidate_files = cand.candidate_files.clone();
        let candidate_assets = cand.candidate_assets.clone();
        let template = self.templates.verify_template(&cand.template_id)?;
        if template.content_sha256 != cand.template_sha256 {
            return Err(PrototypeError::TemplateInvalid {
                template_id: cand.template_id.clone(),
                reason: "template changed since preview".into(),
            });
        }
        let mut licenses: BTreeMap<_, _> = candidate_assets
            .iter()
            .map(|(rel, bytes)| {
                let license = if template.assets.get(rel) == Some(bytes) {
                    template.license.clone()
                } else {
                    "NOASSERTION".into()
                };
                (rel.clone(), license)
            })
            .collect();
        for asset in &cand.proposal.assets {
            licenses.insert(asset.rel_path.clone(), asset.license.clone());
        }
        let title = cand
            .initial_observation
            .states
            .get("title")
            .cloned()
            .unwrap_or_else(|| project_id.clone());

        // Second target check right before disk mutation: ignore `running_targets` self-mark,
        // still require target_root strictly inside workspace and zero pre-existing external files.
        self.validate_target_dir(&ws_root, &target_root, false)?;

        // Stage atomically inside a workspace-local temp dir outside target_root.
        let publish_res = (|| -> Result<(), PrototypeError> {
            // Never derive a cleanup path from a request id or delete a competing writer's files.
            let staging = tempfile::Builder::new()
                .prefix(".forge-proto-")
                .tempdir_in(&ws_root)?;
            let name =
                target_root
                    .file_name()
                    .ok_or_else(|| PrototypeError::UnauthorizedTarget {
                        target: target_root.clone(),
                        workspace: ws_root.clone(),
                    })?;
            let staging_dir = staging.path().join(name);
            fs::create_dir(&staging_dir)?;
            let mut file_index = 0usize;
            for (rel_path, content) in &candidate_files {
                check_path_within_root(&staging_dir, rel_path)?;
                if let Some(PublishFault::FailAtFile(fail_idx)) = fault {
                    if file_index == fail_idx {
                        return Err(PrototypeError::PublishFailed {
                            target: target_root.clone(),
                            reason: format!("injected publish fault at file index {fail_idx}"),
                        });
                    }
                }
                let dst = staging_dir.join(rel_path);
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent).map_err(PrototypeError::Io)?;
                }
                fs::write(&dst, content.as_bytes()).map_err(PrototypeError::Io)?;
                file_index += 1;
            }
            for (rel_path, bytes) in &candidate_assets {
                check_path_within_root(&staging_dir, rel_path)?;
                if let Some(PublishFault::FailAtFile(fail_idx)) = fault {
                    if file_index == fail_idx {
                        return Err(PrototypeError::PublishFailed {
                            target: target_root.clone(),
                            reason: format!("injected publish fault at asset index {fail_idx}"),
                        });
                    }
                }
                let dst = staging_dir.join(rel_path);
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent).map_err(PrototypeError::Io)?;
                }
                fs::write(&dst, bytes).map_err(PrototypeError::Io)?;
                file_index += 1;
            }
            ForgeProject::open_with_asset_licenses(&staging_dir, &licenses)?;
            self.validate_target_dir(&ws_root, &target_root, false)?;
            if target_root.exists() {
                fs::remove_dir(&target_root).map_err(PrototypeError::Io)?;
            }
            if let Some(parent) = target_root.parent() {
                fs::create_dir_all(parent).map_err(PrototypeError::Io)?;
            }
            fs::rename(&staging_dir, &target_root).map_err(PrototypeError::Io)?;
            Ok(())
        })();

        if let Err(err) = publish_res {
            self.running_targets
                .remove(&normalize_target_key(&target_root));
            if let Some(mut cand) = self.active_candidates.remove(request_id) {
                cand.preview.close();
            }
            return Err(err);
        }

        // Publish succeeded: finalize candidate preview cleanup, open as an ordinary AGE project,
        // and update recent projects store. Keep target registered as running only until caller closes it.
        if let Some(mut cand) = self.active_candidates.remove(request_id) {
            cand.preview.close();
        }
        self.completed_requests.insert(request_id.to_string());

        let mut app_session = ForgeAppSession::open(&target_root)?;
        app_session.set_mode(InteractionMode::Create);
        recents.record(RecentProjectEntry {
            project_id,
            kind,
            title,
            root: target_root,
            revision_seq: app_session.project.revision.seq,
        })?;
        Ok(app_session)
    }

    fn validate_target_dir(
        &self,
        authorized_ws: &Path,
        target_root: &Path,
        check_running_conflict: bool,
    ) -> Result<(), PrototypeError> {
        if !authorized_ws.is_dir() || is_reparse_or_symlink(authorized_ws)? {
            return Err(PrototypeError::UnauthorizedTarget {
                target: target_root.to_path_buf(),
                workspace: authorized_ws.to_path_buf(),
            });
        }
        let canon_ws =
            fs::canonicalize(authorized_ws).map_err(|_| PrototypeError::UnauthorizedTarget {
                target: target_root.to_path_buf(),
                workspace: authorized_ws.to_path_buf(),
            })?;

        let resolved_target = if target_root.is_absolute() {
            lexical_normalize(target_root)
        } else {
            lexical_normalize(&canon_ws.join(target_root))
        };

        // Normalize canon_ws prefix safely on Windows/POSIX.
        let norm_ws = normalize_target_key(&canon_ws);
        let norm_target = normalize_target_key(&resolved_target);

        if norm_target == norm_ws {
            return Err(PrototypeError::UnauthorizedTarget {
                target: target_root.to_path_buf(),
                workspace: authorized_ws.to_path_buf(),
            });
        }

        // Walk upward to first existing ancestor to catch symlink escapes & verify containment.
        let mut cursor = resolved_target.clone();
        while !cursor.exists() {
            if let Some(parent) = cursor.parent() {
                cursor = parent.to_path_buf();
            } else {
                return Err(PrototypeError::UnauthorizedTarget {
                    target: target_root.to_path_buf(),
                    workspace: authorized_ws.to_path_buf(),
                });
            }
        }
        if is_reparse_or_symlink(&cursor)? {
            return Err(PrototypeError::UnauthorizedTarget {
                target: target_root.to_path_buf(),
                workspace: authorized_ws.to_path_buf(),
            });
        }
        let canon_ancestor =
            fs::canonicalize(&cursor).map_err(|_| PrototypeError::UnauthorizedTarget {
                target: target_root.to_path_buf(),
                workspace: authorized_ws.to_path_buf(),
            })?;
        if !canon_ancestor.starts_with(&canon_ws) {
            return Err(PrototypeError::UnauthorizedTarget {
                target: target_root.to_path_buf(),
                workspace: authorized_ws.to_path_buf(),
            });
        }
        if check_running_conflict && self.running_targets.contains(&norm_target) {
            return Err(PrototypeError::TargetInUse {
                target: target_root.to_path_buf(),
            });
        }

        if target_root.exists() {
            if is_reparse_or_symlink(target_root)? {
                return Err(PrototypeError::UnauthorizedTarget {
                    target: target_root.to_path_buf(),
                    workspace: authorized_ws.to_path_buf(),
                });
            }
            if !target_root.is_dir() {
                return Err(PrototypeError::TargetOccupied {
                    target: target_root.to_path_buf(),
                });
            }
            let canon_target = fs::canonicalize(target_root)?;
            if !canon_target.starts_with(&canon_ws) {
                return Err(PrototypeError::UnauthorizedTarget {
                    target: target_root.to_path_buf(),
                    workspace: authorized_ws.to_path_buf(),
                });
            }
            if fs::read_dir(&canon_target)?.next().is_some() {
                return Err(PrototypeError::TargetOccupied {
                    target: target_root.to_path_buf(),
                });
            }
        }

        Ok(())
    }
}

fn drop_session(mut session: PreviewSession) {
    session.close();
}

fn derive_project_id(target_root: &Path) -> String {
    target_root
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("autoforge-prototype")
        .to_string()
}

fn normalize_target_key(path: &Path) -> PathBuf {
    if let Ok(canon) = fs::canonicalize(path) {
        return canon;
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else if let Ok(cwd) = std::env::current_dir() {
        cwd.join(path)
    } else {
        path.to_path_buf()
    };
    lexical_normalize(&abs)
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn baseline_revision(project_id: &str, files: &BTreeMap<String, String>) -> ProjectRevision {
    let file_hashes = files
        .iter()
        .map(|(k, v)| (k.clone(), sha256_hex(v.as_bytes())))
        .collect();
    ProjectRevision {
        project_id: project_id.to_string(),
        seq: 0,
        files: file_hashes,
        assets: BTreeMap::new(),
        schema_id: DEFAULT_SCHEMA_ID.into(),
    }
}

fn apply_changeset_in_memory(files: &mut BTreeMap<String, String>, cs: &Changeset) {
    for edit in &cs.edits {
        let text = String::from_utf8_lossy(&edit.new_bytes).into_owned();
        match edit.kind {
            FileEditKind::Create | FileEditKind::Modify => {
                files.insert(edit.rel_path.clone(), text);
            }
        }
    }
}

fn observe_raw_template(
    project_id: &str,
    files: &BTreeMap<String, String>,
    registry: &OwnerRegistry,
) -> Result<Observation, RuntimeError> {
    let mut session = PreviewSession::start(
        PreviewRequest {
            project_id: project_id.to_string(),
            revision_seq: 0,
            candidate_files: files.clone(),
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport: ViewportTransform::default(),
        },
        Some(registry.clone()),
    )?;
    let obs = session.observe()?;
    session.close();
    Ok(obs)
}

fn combine_context_files(
    files: &BTreeMap<String, String>,
    assets: &BTreeMap<String, Vec<u8>>,
) -> BTreeMap<String, String> {
    let mut combined = files.clone();
    for (rel, bytes) in assets {
        if (rel == "app_data.json" || (rel.starts_with("assets/") && rel.ends_with(".json")))
            && !combined.contains_key(rel)
        {
            if let Ok(text) = std::str::from_utf8(bytes) {
                combined.insert(rel.clone(), text.to_string());
            }
        }
    }
    combined
}

fn build_prototype_model_prompt(
    kind: PrototypeKind,
    template_id: &str,
    project_id: &str,
    user_prompt: &str,
) -> String {
    match kind {
        PrototypeKind::App if template_id == "app-workbench-mit" => format!(
            "Build a real desktop application for project `{project_id}` matching the user's request: \"{user_prompt}\".\n\
            Requirements:\n\
            1. Customize `src/front/app.at` (`widget App`) and `app_data.json` so tabs, controls (`input`, `button`, `select`, `checkbox`, `switch`, `slider`, `progress`, `scrollable {{ list {{ source: \"todos\" }} }}`), headings, and initial seeded tasks directly reflect \"{user_prompt}\".\n\
            2. Keep valid AutoUI syntax: use plain double-quoted strings with `#{{todos.done}}`/`#{{todos.total}}`/`#{{todos.pct}}`/`#{{kv.filter}}` for runtime `app_data.json` interpolation, and backtick `${{.field}}` ONLY for scalar fields declared in `model {{ var ... }}`.\n\
            3. Keep `assets/logo.png` reference and `var synced int = 1` + `button ... {{ onclick: .SyncNow }}` or equivalent interactive handlers so live preview remains interactive."
        ),
        PrototypeKind::App if template_id == "app-notes-mit" => format!(
            "Customize the MIT starter app template `src/front/app.at` for project `{project_id}` according to the user request: \"{user_prompt}\".\n\
            Requirements:\n\
            1. Keep `widget App`, `msg {{ AddNote, EditNote, CycleTheme }}`, `model` fields (`title`, `theme`, `note_draft`, `saved_note`, `note_count`, `status_text`), and the interactive buttons (`Add Note`, `Edit Note`, `Theme`).\n\
            2. Change `var title str` and `var theme str` (and visible `text` headings) so they clearly match \"{user_prompt}\".\n\
            3. Keep valid Auto syntax (`var name type = value`, `.field` reads/writes, `text `...${{.field}}``)."
        ),
        PrototypeKind::App => format!(
            "Customize the MIT starter app template `src/front/app.at` for project `{project_id}` according to the user request: \"{user_prompt}\".\n\
            Requirements:\n\
            1. Keep `widget App` and preserve ALL existing `msg` variants, buttons, `var filter_bound bool = false` / `pending 006` placeholders, and `on` handlers from the starter template.\n\
            2. Change `var title str` and `var theme str` so they match \"{user_prompt}\".\n\
            3. Keep valid Auto syntax (`var name type = value`, `.field` reads/writes, `text `...${{.field}}``)."
        ),
        PrototypeKind::Game2D if template_id == "game-2d-adventure-mit" => format!(
            "Build an interactive 2D game starter project (`{project_id}`) matching the user request: \"{user_prompt}\".\n\
            Requirements:\n\
            1. Customize `src/front/app.at` (`node Hero` with `view-2d` shapes, player `hero`, obstacles, and `Lantern` props on a `32.0`px grid) plus optionally `assets/maps/default.tilemap.json` and `assets/fx/default.fx2d.json` to match the theme and mechanics of \"{user_prompt}\".\n\
            2. Keep valid `use resources: atlas, idle_south` and `use target: Lantern`, plus valid `on Life.Tick` and `on RouteTouch` handlers in Auto syntax.\n\
            3. Place player/props inside `(32.0..=288.0, 32.0..=224.0)` with meaningful names and positions."
        ),
        PrototypeKind::Game2D => format!(
            "Customize the MIT starter 2D Game Home template `src/front/app.at` for project `{project_id}` according to the user request: \"{user_prompt}\".\n\
            Requirements:\n\
            1. Keep `widget App`, `msg {{ EnterGame, SelectChapter }}`, `model` fields (`title`, `theme`, `project_kind` = \"game-2d\", `capability_status`, `entry_count`), and `button \"进入游戏\" {{ onclick: .EnterGame }}`.\n\
            2. Change `var title str`, `var theme str`, and visible home title text so they clearly match \"{user_prompt}\" (2D game).\n\
            3. Do NOT fabricate generated 2D gameplay entities yet; keep `capability_status` indicating waiting for first scene."
        ),
        PrototypeKind::Game3D if template_id == "game-3d-adventure-mit" => format!(
            "Build an interactive 3D game scene & gameplay config (`{project_id}`) matching the user request: \"{user_prompt}\".\n\
            Requirements:\n\
            1. Customize `src/front/app.at` (`node <SceneName> {{ view-3d {{ camera3d ... hemisphereLight ... directionalLight ... pointLight ... primitive3d ... }} }}`) with clear sky/fog lighting, walkable ground slab (`pickable: false`), jumpable step platforms, pillars, and beacon shrine geometry.\n\
            2. Customize `assets/gameplay/default.gameplay3d.json` (`schema: \"forge.gameplay3d.v1\"`, `title`, `objective`, `atmosphere: \"day\"|\"dusk\"|\"night\"`, `collectibles`, `hazards`, `checkpoints`, `goal_beacon`) to match the mood and mechanics of \"{user_prompt}\".\n\
            3. Keep box `width`/`height`/`depth`, cylinder `radius_top`/`radius_bottom`/`height`, and sphere `radius` fields valid."
        ),
        PrototypeKind::Game3D => format!(
            "Customize the MIT starter 3D Game Home template `src/front/app.at` for project `{project_id}` according to the user request: \"{user_prompt}\".\n\
            Requirements:\n\
            1. Keep `widget App`, `msg {{ EnterGame, SelectChapter }}`, `model` fields (`title`, `theme`, `project_kind` = \"game-3d\", `capability_status`, `entry_count`), and `button \"进入游戏\" {{ onclick: .EnterGame }}`.\n\
            2. Change `var title str`, `var theme str`, and visible home title text so they clearly match \"{user_prompt}\" (3D game).\n\
            3. Do NOT fabricate generated 3D meshes yet; keep `capability_status` indicating waiting for first 3D scene."
        ),
    }
}

pub fn reopen_ordinary_project(root: &Path) -> Result<ForgeProject, PrototypeError> {
    Ok(ForgeProject::open(root)?)
}

fn builtin_app_template() -> TemplateSpec {
    let mut files = BTreeMap::new();
    files.insert(
        "src/front/app.at".into(),
        r#"// Ordinary AutoUI Notes Prototype (MIT template)
widget App {
    msg {
        AddNote
        EditNote
        CycleTheme
    }

    model {
        var title str = "Untitled App"
        var theme str = "neutral"
        var note_draft str = "First note"
        var saved_note str = "Ready to write"
        var note_count int = 0
        var status_text str = "App prototype ready"
    }

    view {
        col {
            text `Title: ${.title}`
            text `Theme: ${.theme}`
            text `Notes: ${.note_count}`
            text `Latest: ${.saved_note}`
            input "Write a note..." { value: .note_draft }
            row {
                button "Add Note" { onclick: .AddNote }
                button "Edit Note" { onclick: .EditNote }
                button "Theme" { onclick: .CycleTheme }
            }
            text `Status: ${.status_text}`
            style: "gap-3 p-4"
        }
    }

    on {
        .AddNote -> {
            .note_count += 1
            .saved_note = .note_draft
            .status_text = "Note added"
        }
        .EditNote -> {
            .saved_note = "Updated note item"
            .status_text = "Note edited"
        }
        .CycleTheme -> {
            .theme = "ocean"
            .status_text = "Theme updated"
        }
    }
}
"#
        .into(),
    );
    let assets = BTreeMap::new();
    let content_sha256 = TemplateSpec::compute_sha256(&files, &assets);
    TemplateSpec {
        id: "app-notes-mit".into(),
        kind: PrototypeKind::App,
        license: "MIT".into(),
        files,
        assets,
        content_sha256,
    }
}

fn builtin_game_2d_template() -> TemplateSpec {
    let mut files = BTreeMap::new();
    files.insert(
        "src/front/app.at".into(),
        r#"// Ordinary AutoUI 2D Game Home Prototype (MIT template)
widget App {
    msg {
        EnterGame
        SelectChapter
    }

    model {
        var title str = "Untitled 2D Game"
        var theme str = "warm-village"
        var project_kind str = "game-2d"
        var capability_status str = "Awaiting first scene (006)"
        var entry_count int = 0
    }

    view {
        col {
            text `Game: ${.title}`
            text `Mode: 2D | Theme: ${.theme}`
            button "进入游戏" { onclick: .EnterGame }
            button "场景槽位" { onclick: .SelectChapter }
            text `Status: ${.capability_status}`
            style: "gap-3 p-4"
        }
    }

    on {
        .EnterGame -> {
            .entry_count += 1
            .capability_status = "Entering scene.first (pending 006)"
        }
        .SelectChapter -> {
            .capability_status = "Slot: scene.first (game-2d)"
        }
    }
}
"#
        .into(),
    );
    let assets = BTreeMap::new();
    let content_sha256 = TemplateSpec::compute_sha256(&files, &assets);
    TemplateSpec {
        id: "game-2d-home-mit".into(),
        kind: PrototypeKind::Game2D,
        license: "MIT".into(),
        files,
        assets,
        content_sha256,
    }
}

fn builtin_game_3d_template() -> TemplateSpec {
    let mut files = BTreeMap::new();
    files.insert(
        "src/front/app.at".into(),
        r#"// Ordinary AutoUI 3D Game Home Prototype (MIT template)
widget App {
    msg {
        EnterGame
        SelectChapter
    }

    model {
        var title str = "Untitled 3D Game"
        var theme str = "sunlit-island"
        var project_kind str = "game-3d"
        var capability_status str = "Awaiting first 3D scene (006/007)"
        var entry_count int = 0
    }

    view {
        col {
            text `Game: ${.title}`
            text `Mode: 3D | Theme: ${.theme}`
            button "进入游戏" { onclick: .EnterGame }
            button "场景槽位" { onclick: .SelectChapter }
            text `Status: ${.capability_status}`
            style: "gap-3 p-4"
        }
    }

    on {
        .EnterGame -> {
            .entry_count += 1
            .capability_status = "Entering scene.first (pending 006/007)"
        }
        .SelectChapter -> {
            .capability_status = "Slot: scene.first (game-3d)"
        }
    }
}
"#
        .into(),
    );
    let assets = BTreeMap::new();
    let content_sha256 = TemplateSpec::compute_sha256(&files, &assets);
    TemplateSpec {
        id: "game-3d-home-mit".into(),
        kind: PrototypeKind::Game3D,
        license: "MIT".into(),
        files,
        assets,
        content_sha256,
    }
}

fn primary_entry_rel_path(files: &BTreeMap<String, String>) -> &'static str {
    if files.contains_key("src/main.at") {
        "src/main.at"
    } else {
        "src/front/app.at"
    }
}

fn builtin_game_3d_adventure_template() -> TemplateSpec {
    let mut files = BTreeMap::new();
    files.insert(
        "src/front/app.at".into(),
        r#"// Untitled 3D Game — Starter 3D Sky Ruins (MIT)
node SkyBeaconScene {
    view-3d {
        camera3d cam {
            eye: (0.55, 3.0, 8.4)
            target: (0.0, 1.88, -4.8)
            fov: 36.0
        }
        hemisphereLight hemi {
            sky_color: (0.56, 0.38, 0.88)
            ground_color: (0.25, 0.15, 0.32)
            energy: 0.85
        }
        directionalLight sun {
            direction: (0.45, 0.65, 0.55)
            color: (1.0, 0.80, 0.54)
            energy: 1.9
        }
        pointLight shrine_glow {
            position: (0.0, 3.0, -4.8)
            color: (1.0, 0.61, 0.29)
            energy: 6.0
            distance: 16.0
            decay: 2.0
        }
        pointLight violet_bounce {
            position: (-2.5, 2.8, -1.8)
            color: (0.56, 0.22, 0.94)
            energy: 7.4
            distance: 13.0
            decay: 1.5
        }
        primitive3d ground {
            kind: "box"
            width: 16.0
            height: 0.6
            depth: 16.0
            position: (0.0, -0.3, 0.0)
            scale: (1.0, 1.0, 1.0)
            color: (0.085, 0.067, 0.14)
            pickable: false
        }
        primitive3d step_platform {
            kind: "box"
            width: 3.8
            height: 1.0
            depth: 3.2
            position: (0.0, 0.5, -1.6)
            scale: (1.0, 1.0, 1.0)
            color: (0.42, 0.32, 0.58)
            pickable: true
        }
        primitive3d upper_terrace {
            kind: "box"
            width: 4.4
            height: 1.1
            depth: 3.0
            position: (0.0, 0.55, -4.8)
            scale: (1.0, 1.0, 1.0)
            color: (0.59, 0.42, 0.74)
            pickable: true
        }
        primitive3d west_arch_pillar {
            kind: "box"
            width: 1.3
            height: 3.4
            depth: 1.6
            position: (-4.2, 1.7, 0.6)
            scale: (1.0, 1.0, 1.0)
            color: (0.36, 0.24, 0.45)
            pickable: true
        }
        primitive3d east_watch_pillar {
            kind: "cylinder"
            radius_top: 0.65
            radius_bottom: 0.65
            height: 2.8
            position: (3.6, 1.4, -2.4)
            scale: (1.0, 1.0, 1.0)
            color: (0.87, 0.39, 0.24)
            pickable: true
        }
        // @glb beacon_pedestal assets/beacon.glb
        primitive3d beacon_pedestal {
            kind: "cylinder"
            radius_top: 0.10
            radius_bottom: 0.85
            height: 1.6
            rotation: (0.0, 0.16, 0.0)
            position: (0.0, 1.9, -4.8)
            scale: (1.0, 1.0, 1.0)
            color: (0.74, 0.59, 0.95)
            emissive: (0.49, 0.30, 0.43)
            pickable: true
        }
        primitive3d stair_base {
            kind: "box"
            width: 5.0
            height: 0.30
            depth: 3.9
            position: (0.0, 0.15, -1.50)
            color: (0.28, 0.20, 0.42)
            pickable: true
        }
        primitive3d stair_middle {
            kind: "box"
            width: 4.40
            height: 0.64
            depth: 3.50
            position: (0.0, 0.32, -1.54)
            color: (0.36, 0.27, 0.54)
            pickable: true
        }
        // @glb west_gate assets/arcade.glb
        primitive3d west_gate {
            kind: "box"
            position: (-7.25, 0.0, -12.0)
            scale: (1.0, 1.0, 1.0)
            rotation: (0.0, 0.23, 0.0)
            pickable: true
        }
        // @glb east_gate assets/arcade.glb
        primitive3d east_gate {
            kind: "box"
            position: (10.3, 0.0, -18.0)
            scale: (1.0, 0.79, 1.0)
            rotation: (0.0, -0.32, 0.0)
            pickable: true
        }
        // @glb dawn_tower assets/tower.glb
        primitive3d dawn_tower {
            kind: "box"
            position: (4.75, 0.0, -12.8)
            scale: (1.0, 1.0, 1.0)
            rotation: (0.0, -0.35, 0.0)
            pickable: true
        }
        // @glb skyline assets/skyline.glb
        primitive3d skyline {
            kind: "box"
            position: (0.0, 0.0, -14.0)
            scale: (1.0, 1.0, 1.0)
            pickable: false
        }
    }
}
"#
        .into(),
    );
    let mut assets = BTreeMap::from([
        (
            "assets/arcade.glb".into(),
            include_bytes!("../assets/sky-ruins/arcade.glb").to_vec(),
        ),
        (
            "assets/tower.glb".into(),
            include_bytes!("../assets/sky-ruins/tower.glb").to_vec(),
        ),
        (
            "assets/beacon.glb".into(),
            include_bytes!("../assets/sky-ruins/beacon.glb").to_vec(),
        ),
        (
            "assets/skyline.glb".into(),
            include_bytes!("../assets/sky-ruins/skyline.glb").to_vec(),
        ),
    ]);
    let mut gameplay = forge_runtime::ForgeGameplay3dDoc::skybeacon_preset();
    // Anchor the goal ring at the monument and keep the animated crown above its tip.
    if let Some(beacon) = &mut gameplay.goal_beacon {
        beacon.pos = [0.0, 1.9, -4.8];
    }
    if let Ok(gp_bytes) = serde_json::to_vec_pretty(&gameplay) {
        assets.insert(forge_runtime::DEFAULT_GAMEPLAY3D_REL.into(), gp_bytes);
    }
    let content_sha256 = TemplateSpec::compute_sha256(&files, &assets);
    TemplateSpec {
        id: "game-3d-adventure-mit".into(),
        kind: PrototypeKind::Game3D,
        license: "MIT".into(),
        files,
        assets,
        content_sha256,
    }
}

fn builtin_app_workbench_template() -> TemplateSpec {
    let mut files = BTreeMap::new();
    files.insert(
        "src/front/app.at".into(),
        r##"// @theme Solarized dark
// AutoForge Production Workbench App Template (MIT)
widget App {
    msg {
        SyncNow
    }
    model {
        var title str = "Untitled App"
        var theme str = "Solarized dark"
        var synced int = 1
    }
    on {
        .SyncNow -> { .synced += 1 }
    }
    view {
        col {
            style: "gap-4 px-4 py-5 w-full overflow-y-auto accent-[#aaa1ff]"
            row {
                style: "gap-4 px-2 w-full flex-wrap"
                image "Logo" {
                    src: "assets/logo.png"
                }
                text "Untitled App" {
                    style: "text-2xl font-bold text-foreground max-w-sm"
                }
                progress "" {
                    style: "w-full"
                    bind: "@todos.ratio"
                    min: 0
                    max: 1
                }
                text "#{todos.pct} complete" {
                    style: "text-lg font-medium text-foreground"
                }
            }
            card {
                style: "items-center px-4 py-6 gap-3 rounded-xl"
                text "Focus · #{timer.pomodoro.state} · #{kv.sessions_done} sessions" {
                    style: "text-lg font-semibold text-foreground"
                }
                text "#{timer.pomodoro.mmss}" {
                    style: "text-8xl font-bold text-foreground"
                }
                progress "" {
                    style: "w-full max-w-xl justify-center"
                    bind: "@timer.pomodoro.ratio"
                    min: 0
                    max: 1
                }
                row {
                    style: "gap-3 w-full max-w-xl pt-3"
                    button "Start" {
                        style: "w-full bg-primary text-primary-foreground text-lg font-semibold px-2 py-3 rounded-lg"
                        onclick: "@timer:start:pomodoro:1500"
                    }
                    button "Pause" {
                        style: "w-full bg-secondary text-foreground text-lg font-semibold px-2 py-3 border rounded-lg"
                        onclick: "@timer:pause:pomodoro"
                    }
                    button "Reset" {
                        style: "w-full bg-secondary text-foreground text-lg font-semibold px-2 py-3 border rounded-lg"
                        onclick: "@timer:reset:pomodoro:1500"
                    }
                }
            }
            card {
                style: "p-4 rounded-xl"
                tabs {
                    style: "flex-row justify-between gap-3 text-base"
                    options: "tasks|settings"
                    text "#{todos.done} of #{todos.total} tasks completed" {
                        style: "w-full text-right text-base font-medium text-foreground"
                    }
                    page "Tasks" {
                        id: "tasks"
                        style: "gap-4"
                        row {
                            style: "gap-3 flex-wrap"
                            input "Add item..." {
                                style: "text-base px-4 py-3 rounded-lg"
                                bind: "new_task"
                                placeholder: "Write a task & press Enter..."
                                on_submit: "@list:add:todos:new_task:new_tag"
                            }
                            select "Tag" {
                                style: "text-sm rounded-full"
                                bind: "new_tag"
                                options: "Focus|Work|Study|Personal|UI|App"
                            }
                            button "Add" {
                                style: "bg-primary text-primary-foreground text-base font-semibold px-5 py-3 rounded-lg"
                                onclick: "@list:add:todos:new_task:new_tag"
                            }
                            button "Sync" {
                                style: "bg-secondary text-foreground text-base px-4 py-3 border rounded-lg"
                                onclick: .SyncNow
                            }
                        }
                        row {
                            style: "gap-3"
                            input "Search..." {
                                style: "text-base px-4 py-2 rounded-lg"
                                bind: "search"
                                placeholder: "Search tasks or tags..."
                            }
                            select "Show" {
                                style: "text-sm rounded-full"
                                bind: "filter"
                                options: "All|Active|Done"
                            }
                        }
                        scrollable {
                            style: "max-h-48"
                            list {
                                style: "text-base gap-2"
                                source: "todos"
                            }
                        }
                    }
                    page "Settings" {
                        id: "settings"
                        style: "gap-4"
                        text "Workspace Preferences" {
                            style: "text-lg font-semibold text-foreground"
                        }
                        select "Filter by tag" {
                            style: "flex-wrap text-sm"
                            bind: "tag_filter"
                            options: "All|Focus|Work|Study|Personal|UI|App"
                        }
                        checkbox "Compact Layout" {
                            bind: "compact_mode"
                        }
                        switch "Notifications" {
                            bind: "notify_enabled"
                        }
                        slider "Font Scale" {
                            bind: "font_scale"
                            min: 12
                            max: 24
                        }
                        text "Compact Mode Active: dense rows enabled." {
                            when: "compact_mode == true"
                            style: "text-sm text-accent-foreground"
                        }
                    }
                }
            }
        }
    }
}
"##
        .into(),
    );

    let mut assets = BTreeMap::new();
    let app_data_json =
        serde_json::to_vec_pretty(&forge_runtime::AppDataStore::default()).unwrap_or_default();
    assets.insert(forge_runtime::DEFAULT_APP_DATA_REL.into(), app_data_json);
    assets.insert("assets/logo.png".into(), encode_badge_png_32x32());

    let content_sha256 = TemplateSpec::compute_sha256(&files, &assets);
    TemplateSpec {
        id: "app-workbench-mit".into(),
        kind: PrototypeKind::App,
        license: "MIT".into(),
        files,
        assets,
        content_sha256,
    }
}

fn builtin_game_2d_adventure_template() -> TemplateSpec {
    let mut files = BTreeMap::new();
    files.insert(
        "src/resources.at".into(),
        r#"// Starter 2D sprite atlas & directional frames (MIT)
let atlas = image2d.png("assets/atlas.png")
let idle_south = frame2d.at(atlas, 0, 0, 32, 32)
let idle_east = frame2d.at(atlas, 32, 0, 32, 32)
let idle_north = frame2d.at(atlas, 64, 0, 32, 32)
let idle_west = frame2d.at(atlas, 96, 0, 32, 32)
let walk_south = frame2d.at(atlas, 0, 32, 32, 32)
let walk_east = frame2d.at(atlas, 32, 32, 32, 32)
let walk_north = frame2d.at(atlas, 64, 32, 32, 32)
let walk_west = frame2d.at(atlas, 96, 32, 32, 32)
"#
        .into(),
    );
    files.insert(
        "src/target.at".into(),
        r#"// Reusable 2D interactive lantern/chest target node (MIT)
node Lantern {
    model {
        hits int = 0
    }
    msg {
        Touch
    }
    on {
        .Touch -> {
            .hits += 1
        }
    }
    view-2d {
        shape2d body {
            kind: quad
            size: (24.0, 24.0)
            visible: true
        }
    }
}
"#
        .into(),
    );
    files.insert(
        "src/front/app.at".into(),
        r#"// Untitled 2D Game — Starter Adventure Scene2D (MIT)
use resources: atlas, idle_south
use target: Lantern

node Hero {
    model {
        last_node i32 = -1
        vx f32 = 0.0
        vy f32 = 0.0
        speed f32 = 120.0
        facing i32 = 0
        frame_y i32 = 0
        touches i32 = 0
    }
    msg {
        RouteTouch
    }
    on RouteTouch {
        let px f32 = row.world(1, 0)
        let py f32 = row.world(1, 1)
        let s Cast2D = query2d.segment(1, true, px, py, px, py + 40.0)
        if s.node >= 0 {
            let sent i32 = instance.dispatch(s.node, "Touch")
            touches = touches + sent
        }
    }
    on Life.Tick {
        let ix f32 = input.x()
        let iy f32 = input.y()
        vx = ix
        vy = iy
        if ix != 0.0 {
            if iy != 0.0 {
                vx = ix * 0.70710677
                vy = iy * 0.70710677
            }
        }
        let dt f32 = tick.dt()
        let dx f32 = vx * speed * dt
        let dy f32 = vy * speed * dt
        let px f32 = row.world(1, 0)
        let py f32 = row.world(1, 1)
        let q Sweep2D = query2d.sweep(1, true, dx, dy)
        let nx f32 = px + dx * q.t
        let ny f32 = py + dy * q.t
        let placed i32 = row.place(1, nx, ny)
        let s Cast2D = query2d.segment(1, true, nx, ny, nx, ny + 40.0)
        facing = 0
        if ix > 0.0 {
            facing = 1
        } else {
            if ix < 0.0 {
                facing = 3
            } else {
                if iy > 0.0 {
                    facing = 2
                } else {
                    if iy < 0.0 {
                        facing = 0
                    }
                }
            }
        }
        frame_y = 0
        if nx != px {
            frame_y = 4
        }
        if ny != py {
            frame_y = 4
        }
        let frame_ord i32 = facing + frame_y
        let token i32 = render2d.spawn("hero", nx, ny)
        let framed i32 = render2d.frame(token, "assets/atlas.png", frame_ord, 0)
        vx = nx - px
        vy = ny - py
        last_node = s.node
    }
    view-2d {
        shape2d ground {
            kind: quad
            position: (160.0, 128.0)
            size: (320.0, 256.0)
            visible: true
            layer: render-only
        }
        shape2d hero {
            kind: quad
            position: (64.0, 96.0)
            size: (32.0, 32.0)
            image: atlas
            frame: idle_south
        }
        shape2d wall_east {
            kind: quad
            position: (288.0, 128.0)
            size: (32.0, 192.0)
        }
        shape2d wall_north {
            kind: quad
            position: (160.0, 224.0)
            size: (192.0, 32.0)
        }
        Lantern lantern_a {
            position: (128.0, 144.0)
            size: (24.0, 24.0)
        }
        Lantern lantern_b {
            position: (208.0, 144.0)
            size: (24.0, 24.0)
        }
    }
}
"#
        .into(),
    );

    let mut assets = forge_runtime::torchkeep::starter_assets();
    let mut tilemap = forge_runtime::ForgeTileMapDoc::default();
    for x in 0..10 {
        for y in 0..8 {
            tilemap.paint_tile(0, x, y, 0, None);
            if x == 0 || x == 9 || y == 0 || y == 7 {
                tilemap.paint_tile(1, x, y, 4, Some(2));
            }
        }
    }
    if let Ok(tm_bytes) = serde_json::to_vec_pretty(&tilemap) {
        assets.insert(forge_runtime::DEFAULT_TILEMAP_REL.into(), tm_bytes);
    }
    let mut fx = forge_runtime::ForgeFxLightingDoc::default();
    // The two lanterns carry their own radial glow in world space. Additional
    // screen-space lights are still available through the FX editor.
    fx.lights.clear();
    if let Ok(fx_bytes) = serde_json::to_vec_pretty(&fx) {
        assets.insert(forge_runtime::DEFAULT_FX_DOC_REL.into(), fx_bytes);
    }
    if let Ok(gp_bytes) =
        serde_json::to_vec_pretty(&forge_runtime::ForgeGameplay2dDoc::torchkeep_preset())
    {
        assets.insert(forge_runtime::DEFAULT_GAMEPLAY2D_REL.into(), gp_bytes);
    }

    let content_sha256 = TemplateSpec::compute_sha256(&files, &assets);
    TemplateSpec {
        id: "game-2d-adventure-mit".into(),
        kind: PrototypeKind::Game2D,
        license: "MIT".into(),
        files,
        assets,
        content_sha256,
    }
}

fn encode_badge_png_32x32() -> Vec<u8> {
    let width = 32u32;
    let height = 32u32;
    // Two rounded strokes on transparency so the mark also works on light layouts.
    let stroke = |x: f32, y: f32, x0: f32, y0: f32, dx: f32, dy: f32| {
        let t = (((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        let distance = (x - x0 - t * dx).hypot(y - y0 - t * dy);
        (4.7 - distance).clamp(0.0, 1.0)
    };
    let mut raw = Vec::with_capacity((height * (1 + width * 4)) as usize);
    for y in 0..height {
        raw.push(0); // filter 0
        for x in 0..width {
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            let alpha =
                stroke(x, y, 5.0, 24.0, 13.0, -16.0).max(stroke(x, y, 21.0, 24.0, 6.0, -7.5));
            raw.extend_from_slice(&[0x5c, 0xe7, 0xc1, (255.0 * alpha).round() as u8]);
        }
    }
    encode_rgba_png(width, height, &raw)
}

fn encode_rgba_png(width: u32, height: u32, filtered_raw: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }
    fn adler32(data: &[u8]) -> u32 {
        let mut s1 = 1u32;
        let mut s2 = 0u32;
        for &b in data {
            s1 = (s1 + u32::from(b)) % 65521;
            s2 = (s2 + s1) % 65521;
        }
        (s2 << 16) | s1
    }
    fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(tag);
        out.extend_from_slice(payload);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    let mut zlib = Vec::with_capacity(filtered_raw.len() + 11);
    zlib.extend_from_slice(&[0x78, 0x01, 0x01]);
    let len = filtered_raw.len() as u16;
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(filtered_raw);
    zlib.extend_from_slice(&adler32(filtered_raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);
    png
}
