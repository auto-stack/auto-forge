use crate::mode::InteractionMode;
use crate::session::{ForgeAppError, ForgeAppSession};
use forge_agent::policy::{validate_proposal, ProposalPolicy};
use forge_agent::protocol::{AgentError, ContextSnapshot, TargetScope};
use forge_agent::provider::{AgentPort, CancelToken, ProviderReply};
use forge_agent::secret::{redact_secrets, SecretString};
use forge_project::{
    Changeset, ForgeProject, ProjectError, ProjectRevision, PublishFault, SourceEntryKind,
    SourceIndex, SourceKey,
};
use forge_runtime::{
    LanguagePort, Observation, PreviewGrants, PreviewRequest, PreviewSession, RuntimeError,
    SourceDiagnostic,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

static NEXT_SLOT_SEQ: AtomicU64 = AtomicU64::new(1);

// History keeps accepted job tokens across process restarts and Undo. The
// process-local sequence is only a tie-breaker within one clock tick.
pub(crate) fn creation_id(kind: &str, revision: u64) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = NEXT_SLOT_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{kind}-r{revision}-{stamp:x}-{}-{seq}", std::process::id())
}

pub const MEMORY_REL_PATH: &str = ".forge/memory.json";

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CreationSlot {
    pub project_id: String,
    pub revision_seq: u64,
    pub owner_key: SourceKey,
    pub action: String,
    pub target_kind: String,
}

impl CreationSlot {
    /// A user answering a creation question authorizes its handler and binding
    /// state. Resolve each member from that handler's component, never from the
    /// current editor selection or a file or key supplied by the provider.
    fn binding_scope(&self, project: &ForgeProject) -> Result<TargetScope, ProgressiveError> {
        if self.project_id != project.revision.project_id
            || self.revision_seq != project.revision.seq
        {
            return Err(ProgressiveError::StaleOrClosedProject(
                self.project_id.clone(),
            ));
        }
        let invalid =
            || AgentError::ScopeViolation(format!("Invalid slot owner `{}`.", self.owner_key));
        let index = &project.source_index;
        let owner = index.get(&self.owner_key).ok_or_else(invalid)?;
        if !matches!(&owner.kind, SourceEntryKind::Handler { msg } if msg == &self.action) {
            return Err(invalid().into());
        }
        let fields: &[&str] = match (self.action.as_str(), self.target_kind.as_str()) {
            ("EnterGame", "game-2d" | "game-3d" | "scene") => &[
                "slot_bound",
                "capability_status",
                "scene_name",
                "status_text",
            ],
            ("FilterFavorites" | "FilterByFavorites", "app-filter" | "filter") => {
                &["filter_bound", "status_text", "filter_mode"]
            }
            _ => return Err(invalid().into()),
        };
        // New members do not have keys in this revision. Authorize their
        // component only for the creation transaction, then verify its
        // protected source against the original before allowing a preview.
        let mut component = self.owner_key.clone();
        component.member_path.clear();
        let mut keys = vec![self.owner_key.clone(), component];
        for &name in fields {
            let mut key = self.owner_key.clone();
            key.member_path = vec!["model".into(), name.into()];
            let Some(field) = index.get(&key) else {
                continue;
            };
            if field.span.rel_path != owner.span.rel_path
                || !matches!(field.kind, SourceEntryKind::ModelField { .. })
            {
                return Err(invalid().into());
            }
            keys.push(key);
        }
        // Older game homes have a capability status before a binding flag
        // exists. A handler name alone cannot authorize adding members.
        if !keys.iter().any(|key| {
            key.member_path.last().is_some_and(|name| {
                name == fields[0] || (self.action == "EnterGame" && name == "capability_status")
            })
        }) {
            return Err(invalid().into());
        }
        Ok(TargetScope::ExplicitCollection {
            keys,
            confirmed: true,
        })
    }

    /// Remove only the permitted edits from both parsed versions. Everything
    /// else (including other handlers, model declarations, views, comments
    /// and code outside the component) must still match the original source.
    fn check_binding_edit(
        &self,
        project: &ForgeProject,
        scope: &TargetScope,
        files: &BTreeMap<String, String>,
        candidate: &SourceIndex,
    ) -> Result<(), AgentError> {
        let denied = || {
            AgentError::ScopeViolation(format!(
                "The `{}` binding cannot change unrelated source.",
                self.action
            ))
        };
        let TargetScope::ExplicitCollection { keys, .. } = scope else {
            return Err(denied());
        };
        let original = &project.source_index;
        let path = &original
            .get(&self.owner_key)
            .ok_or_else(denied)?
            .span
            .rel_path;
        let protected = |source: &str, index: &SourceIndex| -> Result<String, AgentError> {
            let mut spans = Vec::new();
            for entry in &index.entries {
                if entry.span.rel_path != *path
                    || entry.key.module != self.owner_key.module
                    || entry.key.decl != self.owner_key.decl
                {
                    continue;
                }
                if entry.key == self.owner_key {
                    spans.push(&entry.span);
                } else if original.get(&entry.key).is_none() {
                    if !matches!(
                        entry.kind,
                        SourceEntryKind::ModelField { .. }
                            | SourceEntryKind::MsgVariant { .. }
                            | SourceEntryKind::Handler { .. }
                    ) {
                        return Err(denied());
                    }
                    spans.push(&entry.span);
                } else if keys.contains(&entry.key)
                    && matches!(entry.kind, SourceEntryKind::ModelField { .. })
                {
                    spans.push(entry.value_span.as_ref().ok_or_else(denied)?);
                }
            }
            spans.sort_by_key(|span| span.start);
            let mut unchanged = String::new();
            let mut end = 0;
            for span in spans {
                // Inserting a member also inserts its preceding indentation.
                unchanged.push_str(source.get(end..span.start).ok_or_else(denied)?.trim_end());
                end = span.end;
            }
            unchanged.push_str(source.get(end..).ok_or_else(denied)?.trim_end());
            Ok(unchanged)
        };
        if keys.iter().any(|key| candidate.get(key).is_none())
            || protected(project.source_files.get(path).ok_or_else(denied)?, original)?
                != protected(files.get(path).ok_or_else(denied)?, candidate)?
        {
            return Err(denied());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotBindingState {
    Unbound,
    Bound {
        target_label: String,
        target_rel_path: String,
    },
}

/// Resolves whether a `CreationSlot` is bound strictly from ordinary `.at` source files
/// (never from `.forge/` sidecars).
pub fn resolve_slot_binding(project: &ForgeProject, slot: &CreationSlot) -> SlotBindingState {
    resolve_slot_binding_in_files(&project.source_files, &project.source_index, slot)
}

pub fn resolve_slot_binding_in_files(
    files: &BTreeMap<String, String>,
    index: &SourceIndex,
    slot: &CreationSlot,
) -> SlotBindingState {
    let primary_rel = index
        .get(&slot.owner_key)
        .map(|entry| entry.span.rel_path.clone())
        .or_else(|| {
            files
                .iter()
                .find(|(_, content)| content.contains(&format!(".{}", slot.action)))
                .map(|(rel, _)| rel.clone())
        });

    let Some(rel_path) = primary_rel else {
        return SlotBindingState::Unbound;
    };
    let Some(content) = files.get(&rel_path) else {
        return SlotBindingState::Unbound;
    };

    // Unbound explicit markers present in starter prototypes / unbound UI actions.
    let explicit_unbound = content.contains("var slot_bound bool = false")
        || content.contains("var filter_bound bool = false")
        || content.contains("pending 006")
        || content.contains("Awaiting first")
        || content.contains("UNBOUND_SLOT");

    if explicit_unbound {
        return SlotBindingState::Unbound;
    }

    let explicit_bound = content.contains("var slot_bound bool = true")
        || content.contains("var filter_bound bool = true")
        || files
            .keys()
            .any(|p| p != &rel_path && (p.contains("scene") || p.contains("filter")));

    if explicit_bound && content.contains(&format!(".{}", slot.action)) {
        let target_rel_path = files
            .keys()
            .find(|&p| p != &rel_path && p.ends_with(".at"))
            .cloned()
            .unwrap_or_else(|| rel_path.clone());
        SlotBindingState::Bound {
            target_label: format!("{}:{}", slot.action, slot.target_kind),
            target_rel_path,
        }
    } else {
        SlotBindingState::Unbound
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotQuestion {
    pub question_id: String,
    pub slot: CreationSlot,
    pub prompt: String,
    pub recommendation: String,
    pub base_revision: ProjectRevision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SlotAnswer {
    Describe(String),
    UseRecommendation,
    DeferLater,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SlotTriggerOutcome {
    /// Already bound, disabled, error state, Play or Edit mode — executes normal business path.
    IgnoredBusinessRun,
    /// Single active guidance question for the user.
    NeedsQuestion(Box<SlotQuestion>),
    /// Direct isolated preview ready (when caller already provided sufficient description).
    PreviewReady {
        job_id: String,
        observation: Observation,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SlotAnswerOutcome {
    DeferredOrCancelled,
    PreviewReady {
        job_id: String,
        observation: Observation,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmedPreference {
    pub id: String,
    pub project_id: String,
    pub text: String,
    pub confirmed_at_seq: u64,
    pub source_file_digests: BTreeMap<String, String>,
    pub source_keys: Vec<SourceKey>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct MemoryDisk {
    entries: Vec<ConfirmedPreference>,
}

/// Strictly project-isolated confirmed user preferences saved under `.forge/memory.json`.
#[derive(Clone, Debug)]
pub struct ProjectMemoryStore {
    project_id: String,
    memory_path: PathBuf,
    entries: Vec<ConfirmedPreference>,
}

impl ProjectMemoryStore {
    pub fn open(project: &ForgeProject) -> Result<Self, ProgressiveError> {
        let memory_path = project.roots.root.join(MEMORY_REL_PATH);
        let entries = if memory_path.exists() {
            let raw = fs::read_to_string(&memory_path).map_err(ProgressiveError::Io)?;
            let parsed: MemoryDisk = serde_json::from_str(&raw)?;
            parsed.entries
        } else {
            Vec::new()
        };
        Ok(Self {
            project_id: project.revision.project_id.clone(),
            memory_path,
            entries,
        })
    }

    pub fn list(&self) -> &[ConfirmedPreference] {
        &self.entries
    }

    pub fn confirm(
        &mut self,
        project: &ForgeProject,
        raw_text: &str,
        source_keys: Vec<SourceKey>,
        secrets: &[SecretString],
    ) -> Result<ConfirmedPreference, ProgressiveError> {
        if project.revision.project_id != self.project_id {
            return Err(ProgressiveError::StaleOrClosedProject(
                project.revision.project_id.clone(),
            ));
        }
        let secret_refs: Vec<&SecretString> = secrets.iter().collect();
        let clean = redact_secrets(raw_text, &secret_refs).trim().to_string();
        if clean.is_empty() {
            return Err(ProgressiveError::EmptyPreference);
        }

        let entry = ConfirmedPreference {
            id: creation_id("pref", project.revision.seq),
            project_id: project.revision.project_id.clone(),
            text: clean,
            confirmed_at_seq: project.revision.seq,
            source_file_digests: project.revision.files.clone(),
            source_keys,
        };
        self.entries.push(entry.clone());
        self.persist()?;
        Ok(entry)
    }

    pub fn correct(
        &mut self,
        project: &ForgeProject,
        pref_id: &str,
        new_text: &str,
        secrets: &[SecretString],
    ) -> Result<ConfirmedPreference, ProgressiveError> {
        if project.revision.project_id != self.project_id {
            return Err(ProgressiveError::StaleOrClosedProject(
                project.revision.project_id.clone(),
            ));
        }
        let secret_refs: Vec<&SecretString> = secrets.iter().collect();
        let clean = redact_secrets(new_text, &secret_refs).trim().to_string();
        if clean.is_empty() {
            return Err(ProgressiveError::EmptyPreference);
        }
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.id == pref_id)
            .ok_or_else(|| ProgressiveError::PreferenceNotFound(pref_id.to_string()))?;
        entry.text = clean;
        entry.confirmed_at_seq = project.revision.seq;
        entry.source_file_digests = project.revision.files.clone();
        let updated = entry.clone();
        self.persist()?;
        Ok(updated)
    }

    pub fn delete(&mut self, pref_id: &str) -> Result<bool, ProgressiveError> {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != pref_id);
        let removed = self.entries.len() != before;
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    /// Returns only confirmed preferences whose project identity, source file hashes,
    /// and anchored SourceKeys remain valid for `project`. Never mutates or exposes stale records.
    pub fn valid_preferences_for_context(&self, project: &ForgeProject) -> Vec<String> {
        self.entries
            .iter()
            .filter(|entry| is_preference_valid_for_project(entry, project))
            .map(|entry| entry.text.clone())
            .collect()
    }

    fn persist(&self) -> Result<(), ProgressiveError> {
        if let Some(parent) = self.memory_path.parent() {
            fs::create_dir_all(parent).map_err(ProgressiveError::Io)?;
        }
        let bytes = serde_json::to_vec_pretty(&MemoryDisk {
            entries: self.entries.clone(),
        })?;
        fs::write(&self.memory_path, bytes).map_err(ProgressiveError::Io)?;
        Ok(())
    }
}

fn is_preference_valid_for_project(entry: &ConfirmedPreference, project: &ForgeProject) -> bool {
    if entry.project_id != project.revision.project_id {
        return false;
    }
    if entry.source_file_digests.is_empty() {
        return false;
    }
    for (rel_path, expected_sha) in &entry.source_file_digests {
        if project.revision.files.get(rel_path) != Some(expected_sha) {
            return false;
        }
    }
    for key in &entry.source_keys {
        if project.source_index.get(key).is_none() {
            return false;
        }
    }
    true
}

pub struct ProgressiveCandidate {
    pub job_id: String,
    pub slot: CreationSlot,
    pub slot_key: (String, String, String),
    pub base_revision: ProjectRevision,
    pub changeset: Changeset,
    pub preview: PreviewSession,
    pub initial_observation: Observation,
}

#[derive(Debug, Error)]
pub enum ProgressiveError {
    #[error("project `{0}` is closed or stale; late result ignored")]
    StaleOrClosedProject(String),

    #[error("question `{0}` was not found or already closed")]
    QuestionNotFound(String),

    #[error("slot candidate `{0}` was not found")]
    CandidateNotFound(String),

    #[error("confirmed preference `{0}` was not found")]
    PreferenceNotFound(String),

    #[error("preference text must not be empty")]
    EmptyPreference,

    #[error("request `{0}` was cancelled")]
    Cancelled(String),

    #[error("slot `{0}` remained unbound after model generation and bounded repair")]
    SlotStillUnbound(String),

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

pub struct ProgressiveCoordinator {
    pub policy: ProposalPolicy,
    pub max_repair_attempts: u32,
    pub active_questions: BTreeMap<(String, String, String), SlotQuestion>,
    pub active_candidates: BTreeMap<String, ProgressiveCandidate>,
    pub closed_projects: BTreeSet<String>,
    pub cancelled_jobs: BTreeSet<String>,
    secrets: Vec<SecretString>,
}

impl Default for ProgressiveCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl ProgressiveCoordinator {
    pub fn new() -> Self {
        Self {
            policy: ProposalPolicy::default(),
            max_repair_attempts: 2,
            active_questions: BTreeMap::new(),
            active_candidates: BTreeMap::new(),
            closed_projects: BTreeSet::new(),
            cancelled_jobs: BTreeSet::new(),
            secrets: Vec::new(),
        }
    }

    pub fn register_secret(&mut self, secret: SecretString) {
        if !secret.is_empty() {
            self.secrets.push(secret);
        }
    }

    pub fn reopen_project(&mut self, project_id: &str) {
        self.closed_projects.remove(project_id);
    }

    pub fn close_project(&mut self, project_id: &str) {
        self.closed_projects.insert(project_id.to_string());
        self.active_questions
            .retain(|(pid, _, _), _| pid != project_id);

        let jobs_to_close: Vec<String> = self
            .active_candidates
            .iter()
            .filter(|(_, cand)| cand.slot.project_id == project_id)
            .map(|(jid, _)| jid.clone())
            .collect();
        for jid in jobs_to_close {
            self.cancelled_jobs.insert(jid.clone());
            if let Some(mut cand) = self.active_candidates.remove(&jid) {
                cand.preview.close();
            }
        }
    }

    pub fn active_question_count(&self, project_id: &str) -> usize {
        self.active_questions
            .keys()
            .filter(|(pid, _, _)| pid == project_id)
            .count()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn trigger_slot(
        &mut self,
        session: &mut ForgeAppSession,
        slot: CreationSlot,
        enabled: bool,
        runtime_has_error: bool,
        initial_description: Option<&str>,
        memory: &ProjectMemoryStore,
        provider: &dyn AgentPort,
        cancel: &CancelToken,
    ) -> Result<SlotTriggerOutcome, ProgressiveError> {
        let pid = session.project.revision.project_id.clone();
        if self.closed_projects.contains(&pid) {
            return Err(ProgressiveError::StaleOrClosedProject(pid));
        }

        // Only Create mode + enabled + no runtime error + Unbound source triggers creation.
        if session.dispatcher.mode != InteractionMode::Create || !enabled || runtime_has_error {
            return Ok(SlotTriggerOutcome::IgnoredBusinessRun);
        }
        if matches!(
            resolve_slot_binding(&session.project, &slot),
            SlotBindingState::Bound { .. }
        ) {
            return Ok(SlotTriggerOutcome::IgnoredBusinessRun);
        }

        let slot_key = (
            slot.project_id.clone(),
            slot.owner_key.canonical(),
            slot.action.clone(),
        );

        // Reuse in-flight candidate or question cleanly (prevents double-click duplicates).
        if let Some((jid, cand)) = self
            .active_candidates
            .iter()
            .find(|(_, c)| c.slot_key == slot_key)
        {
            return Ok(SlotTriggerOutcome::PreviewReady {
                job_id: jid.clone(),
                observation: cand.initial_observation.clone(),
            });
        }
        if let Some(existing_q) = self.active_questions.get(&slot_key) {
            return Ok(SlotTriggerOutcome::NeedsQuestion(Box::new(
                existing_q.clone(),
            )));
        }

        if let Some(desc) = initial_description.filter(|s| !s.trim().is_empty()) {
            let (job_id, observation) = self
                .prepare_slot_preview(session, &slot, &slot_key, desc, memory, provider, cancel)?;
            return Ok(SlotTriggerOutcome::PreviewReady {
                job_id,
                observation,
            });
        }

        let (prompt, recommendation) = default_slot_prompt(&slot);
        let q = SlotQuestion {
            question_id: creation_id("slot-q", slot.revision_seq),
            slot,
            prompt,
            recommendation,
            base_revision: session.project.revision.clone(),
        };
        self.active_questions.insert(slot_key, q.clone());
        Ok(SlotTriggerOutcome::NeedsQuestion(Box::new(q)))
    }

    pub fn answer_question(
        &mut self,
        session: &mut ForgeAppSession,
        question_id: &str,
        answer: SlotAnswer,
        memory: &ProjectMemoryStore,
        provider: &dyn AgentPort,
        cancel: &CancelToken,
    ) -> Result<SlotAnswerOutcome, ProgressiveError> {
        let pid = session.project.revision.project_id.clone();
        if self.closed_projects.contains(&pid) {
            return Err(ProgressiveError::StaleOrClosedProject(pid));
        }

        let found_key = self
            .active_questions
            .iter()
            .find(|(_, q)| q.question_id == question_id)
            .map(|(k, _)| k.clone())
            .ok_or_else(|| ProgressiveError::QuestionNotFound(question_id.to_string()))?;
        let question = self
            .active_questions
            .get(&found_key)
            .cloned()
            .ok_or_else(|| ProgressiveError::QuestionNotFound(question_id.to_string()))?;

        if question.base_revision.seq != session.project.revision.seq
            || question.base_revision.content_digest() != session.project.revision.content_digest()
        {
            self.active_questions.remove(&found_key);
            return Err(ProgressiveError::StaleOrClosedProject(pid));
        }

        let description = match answer {
            SlotAnswer::DeferLater | SlotAnswer::Cancel => {
                self.active_questions.remove(&found_key);
                return Ok(SlotAnswerOutcome::DeferredOrCancelled);
            }
            SlotAnswer::Describe(text) => text,
            SlotAnswer::UseRecommendation => question.recommendation.clone(),
        };

        let (job_id, observation) = self.prepare_slot_preview(
            session,
            &question.slot,
            &found_key,
            &description,
            memory,
            provider,
            cancel,
        )?;
        self.active_questions.remove(&found_key);
        Ok(SlotAnswerOutcome::PreviewReady {
            job_id,
            observation,
        })
    }

    pub fn accept_slot_proposal(
        &mut self,
        session: &mut ForgeAppSession,
        job_id: &str,
        fault: Option<PublishFault>,
    ) -> Result<ProjectRevision, ProgressiveError> {
        let pid = session.project.revision.project_id.clone();
        if self.closed_projects.contains(&pid) || self.cancelled_jobs.contains(job_id) {
            return Err(ProgressiveError::StaleOrClosedProject(pid));
        }

        let Some(mut cand) = self.active_candidates.remove(job_id) else {
            return Err(ProgressiveError::CandidateNotFound(job_id.to_string()));
        };

        if cand.base_revision.seq != session.project.revision.seq
            || cand.base_revision.content_digest() != session.project.revision.content_digest()
        {
            cand.preview.close();
            return Err(ProgressiveError::StaleOrClosedProject(pid));
        }

        let apply_res = session.project.apply_changeset(&cand.changeset, fault);
        cand.preview.close();
        let rev = apply_res?;
        session.restart_live_session_public()?;
        self.active_questions.remove(&cand.slot_key);
        Ok(rev)
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_slot_preview(
        &mut self,
        session: &ForgeAppSession,
        slot: &CreationSlot,
        slot_key: &(String, String, String),
        description: &str,
        memory: &ProjectMemoryStore,
        provider: &dyn AgentPort,
        cancel: &CancelToken,
    ) -> Result<(String, Observation), ProgressiveError> {
        let pid = session.project.revision.project_id.clone();
        let job_id = creation_id("slot-job", session.project.revision.seq);
        let base_rev = session.project.revision.clone();
        let confirmed_prefs = memory.valid_preferences_for_context(&session.project);
        let scope = slot.binding_scope(&session.project)?;
        let paths = forge_agent::context_paths(&session.project, &scope)?;
        let authorized_files = session
            .project
            .source_files
            .iter()
            .filter(|(path, _)| paths.contains(*path))
            .map(|(path, src)| (path.clone(), src.clone()))
            .collect();
        let mut diagnostics: Vec<SourceDiagnostic> = Vec::new();
        let mut attempt = 0_u32;

        loop {
            if self.closed_projects.contains(&pid) || cancel.is_cancelled() {
                self.cancelled_jobs.insert(job_id.clone());
                return Err(ProgressiveError::Cancelled(job_id));
            }

            let ctx = ContextSnapshot::build(
                &pid,
                base_rev.clone(),
                &job_id,
                &slot.action,
                None,
                scope.clone(),
                &authorized_files,
                diagnostics.clone(),
                confirmed_prefs.clone(),
            );

            let prompt_text = build_slot_model_prompt(slot, description, &confirmed_prefs);
            let mut events = Vec::new();
            let reply = provider.propose(&job_id, &ctx, &prompt_text, cancel, &mut |evt| {
                events.push(evt)
            })?;

            // Crucial late-callback / closed-project isolation gate.
            if self.closed_projects.contains(&pid)
                || self.cancelled_jobs.contains(&job_id)
                || cancel.is_cancelled()
            {
                self.cancelled_jobs.insert(job_id.clone());
                return Err(ProgressiveError::Cancelled(job_id));
            }
            if session.project.revision.content_digest() != base_rev.content_digest() {
                return Err(ProgressiveError::StaleOrClosedProject(pid));
            }

            let prop = match reply {
                ProviderReply::Cancelled => return Err(ProgressiveError::Cancelled(job_id)),
                ProviderReply::Clarify(q) => {
                    return Err(ProgressiveError::Agent(AgentError::ClarificationRequired(
                        q.prompt,
                    )));
                }
                ProviderReply::Proposed(p) => p,
            };

            let changeset = validate_proposal(
                &session.project.roots.root,
                &session.project.revision,
                &session.project.source_files,
                &session.project.source_index,
                &ctx,
                &prop,
                &self.policy,
            )?;

            let candidate_files = session.project.preview_files_for_changeset(&changeset)?;
            let candidate_index = SourceIndex::build(&pid, base_rev.seq + 1, &candidate_files)?;
            slot.check_binding_edit(&session.project, &scope, &candidate_files, &candidate_index)?;

            if matches!(
                resolve_slot_binding_in_files(&candidate_files, &candidate_index, slot),
                SlotBindingState::Unbound
            ) {
                if attempt < self.max_repair_attempts {
                    attempt += 1;
                    diagnostics = vec![SourceDiagnostic {
                        rel_path: "src/front/app.at".into(),
                        stage: "slot-binding".into(),
                        code: "forge.slot-unbound".into(),
                        start: 0,
                        end: 0,
                        message: format!(
                            "Proposal must bind `{}` in ordinary `.at` source (set `var slot_bound bool = true` or `var filter_bound bool = true`, remove `pending 006`/`Awaiting first`, and implement the target behavior).",
                            slot.action
                        ),
                    }];
                    continue;
                }
                return Err(ProgressiveError::SlotStillUnbound(slot.action.clone()));
            }

            match LanguagePort::verify_project(&candidate_files) {
                Ok(_) => {
                    let mut preview = PreviewSession::start(
                        PreviewRequest {
                            project_id: pid.clone(),
                            revision_seq: base_rev.seq,
                            candidate_files,
                            candidate_assets: session.project.asset_files.clone(),
                            grants: PreviewGrants::default_minimal(),
                            viewport: session.viewport,
                        },
                        Some(session.registry.clone()),
                    )?;
                    let obs = preview.observe()?;

                    self.active_candidates.insert(
                        job_id.clone(),
                        ProgressiveCandidate {
                            job_id: job_id.clone(),
                            slot: slot.clone(),
                            slot_key: slot_key.clone(),
                            base_revision: base_rev,
                            changeset,
                            preview,
                            initial_observation: obs.clone(),
                        },
                    );
                    return Ok((job_id, obs));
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
                    return Err(ProgressiveError::Runtime(RuntimeError::Execution(msg)));
                }
            }
        }
    }
}

fn default_slot_prompt(slot: &CreationSlot) -> (String, String) {
    if slot.target_kind.starts_with("game") {
        (
            "你希望的第一个场景是什么样的？".into(),
            "创建一个带河流、木桥与向导老人的安静山村首个可游玩场景".into(),
        )
    } else {
        (
            format!("请补充 `{}` 入口的具体行为或筛选条件：", slot.action),
            "按已收藏状态筛选记录，并支持一键切回全部条目".into(),
        )
    }
}

fn build_slot_model_prompt(
    slot: &CreationSlot,
    description: &str,
    confirmed_preferences: &[String],
) -> String {
    let mut s = format!(
        "Bind the unbound creation slot `.{}` (kind: `{}`) according to user description: \"{}\".\n\
         Requirements:\n\
         1. Update ordinary `.at` source file(s) so `.{}` implements the requested feature directly in Auto `widget App` model/view/on.\n\
         2. IMPORTANT binding marker rule: replace `var slot_bound bool = false` with `var slot_bound bool = true` (or `var filter_bound bool = false` with `var filter_bound bool = true`) and remove any `pending 006` / `Awaiting first` placeholder text.\n\
         3. Change only the slot's on-handler and the initial values of its model fields listed in Scope. You can add new model fields, messages and handlers in that component to implement the feature (add the binding flag if missing). Preserve all other source bytes exactly, including comments, title, spacing, blank lines, the whole view, and the final newline. Do not reformat the file, edit other handlers or include assets. Return the complete file.",
        slot.action, slot.target_kind, description, slot.action
    );
    if !confirmed_preferences.is_empty() {
        s.push_str("\nConfirmed Project Preferences (must apply cleanly):\n");
        for pref in confirmed_preferences {
            s.push_str(&format!("- {pref}\n"));
        }
    }
    s
}
