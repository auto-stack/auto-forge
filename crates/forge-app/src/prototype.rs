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
            builtin_game_2d_template(),
            builtin_game_3d_template(),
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
        let project_id = derive_project_id(&req.target_root);
        let base_rev = baseline_revision(&project_id, &template.files);
        let ctx = ContextSnapshot::build(
            &project_id,
            base_rev,
            &req.request_id,
            "src/front/app.at",
            None,
            TargetScope::EmptyBaseline {
                project_kind: req.kind.as_str().into(),
            },
            &template.files,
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
        })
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
        let project_id = derive_project_id(&req.target_root);
        let template_obs = observe_raw_template(&project_id, &template.files, &self.registry)?;

        let base_rev = baseline_revision(&project_id, &template.files);
        let base_index = SourceIndex::build(&project_id, base_rev.seq, &template.files)?;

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
                "src/front/app.at",
                None,
                TargetScope::EmptyBaseline {
                    project_kind: req.kind.as_str().into(),
                },
                &template.files,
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

            let mut prop = match reply {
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

            if prop.base_revision.seq == 0 && prop.context_hash.is_empty() {
                prop.base_revision = base_rev.clone();
                prop.context_hash = ctx.context_hash.clone();
            }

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
                        rel_path: "src/front/app.at".into(),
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

                    if obs.texts == template_obs.texts && obs.states == template_obs.states {
                        drop_session(session);
                        if attempt < self.max_repair_attempts {
                            attempt += 1;
                            diagnostics = vec![SourceDiagnostic {
                                rel_path: "src/front/app.at".into(),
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

        let obs = cand.preview.dispatch_event("EnterGame", &[])?;
        let entry_count = obs
            .states
            .get("entry_count")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(1);
        let capability_status = obs
            .states
            .get("capability_status")
            .cloned()
            .unwrap_or_else(|| format!("Slot {} pending 006", slot.target_kind));

        let event = GameEntryEvent {
            project_id: cand.project_id.clone(),
            kind: cand.request.kind,
            slot_action: slot.action,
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
        let staging_name = format!(".forge-proto-stage-{request_id}");
        let staging_dir = ws_root.join(staging_name);
        if staging_dir.exists() {
            let _ = fs::remove_dir_all(&staging_dir);
        }

        let publish_res = (|| -> Result<(), PrototypeError> {
            fs::create_dir_all(&staging_dir).map_err(PrototypeError::Io)?;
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
            if target_root.exists() {
                // Target may be an empty dir verified right above.
                fs::remove_dir(&target_root).map_err(PrototypeError::Io)?;
            }
            if let Some(parent) = target_root.parent() {
                fs::create_dir_all(parent).map_err(PrototypeError::Io)?;
            }
            fs::rename(&staging_dir, &target_root).map_err(PrototypeError::Io)?;
            Ok(())
        })();

        if let Err(err) = publish_res {
            // Ensure NO half-baked target directory, staging dir, or stale target lock remains.
            let _ = fs::remove_dir_all(&staging_dir);
            if target_root.exists() && is_dir_empty_or_incomplete(&target_root) {
                let _ = fs::remove_dir_all(&target_root);
            }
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

fn is_dir_empty_or_incomplete(dir: &Path) -> bool {
    !dir.join(".forge").join("manifest.json").exists()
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

fn build_prototype_model_prompt(
    kind: PrototypeKind,
    template_id: &str,
    project_id: &str,
    user_prompt: &str,
) -> String {
    match kind {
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
        PrototypeKind::Game2D => format!(
            "Customize the MIT starter 2D Game Home template `src/front/app.at` for project `{project_id}` according to the user request: \"{user_prompt}\".\n\
            Requirements:\n\
            1. Keep `widget App`, `msg {{ EnterGame, SelectChapter }}`, `model` fields (`title`, `theme`, `project_kind` = \"game-2d\", `capability_status`, `entry_count`), and `button \"进入游戏\" {{ onclick: .EnterGame }}`.\n\
            2. Change `var title str`, `var theme str`, and visible home title text so they clearly match \"{user_prompt}\" (2D game).\n\
            3. Do NOT fabricate generated 2D gameplay entities yet; keep `capability_status` indicating waiting for first scene."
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
