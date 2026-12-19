use crate::policy::{validate_proposal, ProposalPolicy};
use crate::protocol::{
    AgentError, ClarificationAnswer, ContextSnapshot, JobRecord, JobState, Proposal, StreamEvent,
    TargetScope, ToolRecord,
};
use crate::provider::{AgentPort, CancelToken, ProviderReply};
use crate::secret::{redact_secrets, SecretString};
use forge_project::journal::forge_dir;
use forge_project::{
    build_multifile_reference_graph, Changeset, ForgeProject, ProjectRevision, PublishFault,
    SourceKey,
};
use forge_runtime::preview::OwnerRegistry;
use forge_runtime::{
    LanguagePort, Observation, PreviewGrants, PreviewRequest, PreviewSession, Selection,
    SourceDiagnostic, ViewportTransform,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static NEXT_JOB_SEQ: AtomicU64 = AtomicU64::new(1);

/// Scope previews and the external request share the same file selection.
pub fn context_paths(
    project: &ForgeProject,
    scope: &TargetScope,
) -> Result<BTreeSet<String>, AgentError> {
    let path_for = |key: &SourceKey| {
        super::policy::target_entry(&project.source_index, key)
            .map(|entry| entry.span.rel_path.clone())
    };
    let mut paths = BTreeSet::new();
    match scope {
        TargetScope::SingleInstance { key } => {
            paths.insert(path_for(key)?);
        }
        TargetScope::ExplicitCollection { keys, .. } => {
            if keys.is_empty() {
                return Err(AgentError::ScopeViolation(
                    "Select one or more targets.".into(),
                ));
            }
            for key in keys {
                paths.insert(path_for(key)?);
            }
        }
        TargetScope::GeneratorRule { rule_key, .. } => {
            paths.insert(path_for(rule_key)?);
            if let Ok(refs) =
                build_multifile_reference_graph(project, &rule_key.module, &rule_key.decl)
            {
                paths.extend(refs.into_iter().map(|reference| reference.rel_path));
            }
        }
        TargetScope::EmptyBaseline { .. } => {
            if !project.source_files.is_empty() || !project.asset_files.is_empty() {
                return Err(AgentError::ScopeViolation(
                    "An existing project requires an explicit edit scope.".into(),
                ));
            }
        }
        TargetScope::ProjectWide { .. } => {
            paths.extend(
                project
                    .source_files
                    .keys()
                    .filter(|k| k.ends_with(".at"))
                    .cloned(),
            );
            for path in [
                forge_runtime::DEFAULT_GAMEPLAY2D_REL,
                forge_runtime::DEFAULT_GAMEPLAY3D_REL,
                forge_runtime::DEFAULT_TILEMAP_REL,
                forge_runtime::DEFAULT_TILESET_REL,
                forge_runtime::DEFAULT_FX_DOC_REL,
                forge_runtime::DEFAULT_INPUT_MAP_REL,
                forge_runtime::DEFAULT_AUDIO_MAP_REL,
            ] {
                if project.asset_files.contains_key(path) {
                    paths.insert(path.to_owned());
                }
            }
        }
    }
    paths.retain(|p| !p.split(['/', '\\']).any(|part| part.starts_with('.')));
    Ok(paths)
}

#[derive(Clone, Debug)]
pub struct JobSubmission {
    pub job_id: String,
    pub state: JobState,
    pub observation: Option<Observation>,
    pub stream_events: Vec<StreamEvent>,
}

pub struct CandidateOutcome {
    pub job_id: String,
    pub proposal: Proposal,
    pub changeset: Changeset,
    pub preview: PreviewSession,
    pub initial_observation: Observation,
}

#[derive(Debug)]
pub enum AsyncJobPreparation {
    Immediate(Box<JobSubmission>),
    Ready {
        job_id: String,
        ctx: Box<ContextSnapshot>,
        record: Box<JobRecord>,
        cancel: CancelToken,
        prompt: String,
    },
}

pub struct AgentOrchestrator {
    pub policy: ProposalPolicy,
    pub max_repair_attempts: u32,
    pub jobs: BTreeMap<String, JobRecord>,
    pub cancel_tokens: BTreeMap<String, CancelToken>,
    pub active_candidates: BTreeMap<String, CandidateOutcome>,
    secrets: Vec<SecretString>,
}

impl Default for AgentOrchestrator {
    fn default() -> Self {
        Self::new(ProposalPolicy::default(), 2)
    }
}

impl AgentOrchestrator {
    pub fn new(policy: ProposalPolicy, max_repair_attempts: u32) -> Self {
        Self {
            policy,
            max_repair_attempts,
            jobs: BTreeMap::new(),
            cancel_tokens: BTreeMap::new(),
            active_candidates: BTreeMap::new(),
            secrets: Vec::new(),
        }
    }

    pub fn register_secret(&mut self, secret: SecretString) {
        if !secret.is_empty() {
            self.secrets.push(secret);
        }
    }

    fn redact(&self, text: &str) -> String {
        let refs: Vec<&SecretString> = self.secrets.iter().collect();
        redact_secrets(text, &refs)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_context(
        &self,
        project: &ForgeProject,
        request_id: &str,
        page_or_scene: &str,
        selection: Option<Selection>,
        scope: TargetScope,
        diagnostics: Vec<SourceDiagnostic>,
        confirmed_preferences: Vec<String>,
    ) -> ContextSnapshot {
        let mut combined_files = BTreeMap::new();
        for rel in context_paths(project, &scope).unwrap_or_default() {
            if let Some(text) = project.source_files.get(&rel) {
                combined_files.insert(rel, text.clone());
            } else if let Some(text) = project
                .asset_files
                .get(&rel)
                .and_then(|b| std::str::from_utf8(b).ok())
            {
                combined_files.insert(rel, text.to_owned());
            }
        }
        ContextSnapshot::build(
            &project.revision.project_id,
            project.revision.clone(),
            request_id,
            page_or_scene,
            selection,
            scope,
            &combined_files,
            diagnostics,
            confirmed_preferences,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn prepare_async_prompt(
        &mut self,
        project: &ForgeProject,
        page_or_scene: &str,
        selection: Option<Selection>,
        scope: TargetScope,
        user_prompt: &str,
        confirmed_preferences: Vec<String>,
    ) -> Result<AsyncJobPreparation, AgentError> {
        context_paths(project, &scope)?;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = forge_dir(&project.roots.root).join("jobs");
        fs::create_dir_all(&dir)?;
        // Reserve the identity across restarts and concurrent Studio processes.
        let (job_id, mut file) = loop {
            let seq = NEXT_JOB_SEQ.fetch_add(1, Ordering::Relaxed);
            let id = format!("job-{stamp:x}-{}-{seq}", std::process::id());
            match fs::File::create_new(dir.join(format!("{id}.json"))) {
                Ok(file) => break (id, file),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let cancel = CancelToken::new();
        self.cancel_tokens.insert(job_id.clone(), cancel.clone());

        let ctx = self.build_context(
            project,
            &job_id,
            page_or_scene,
            selection,
            scope.clone(),
            Vec::new(),
            confirmed_preferences,
        );

        let mut record = JobRecord {
            job_id: job_id.clone(),
            project_id: project.revision.project_id.clone(),
            prompt: self.redact(user_prompt),
            base_revision: project.revision.clone(),
            context_hash: ctx.context_hash.clone(),
            state: JobState::Queued,
            proposal: None,
            tool_records: Vec::new(),
            diagnostics: Vec::new(),
            repair_attempts: 0,
            max_repair_attempts: self.max_repair_attempts,
            pending_scope: None,
        };
        file.write_all(
            self.redact(&serde_json::to_string_pretty(&record)?)
                .as_bytes(),
        )?;
        drop(file);

        let clarify_question = match &scope {
            TargetScope::ExplicitCollection {
                keys,
                confirmed: false,
            } => Some(crate::protocol::ClarificationQuestion {
                question_id: format!("clarify-{job_id}"),
                prompt: format!(
                    "Confirm modifying {} target(s) in {}?",
                    keys.len(),
                    page_or_scene
                ),
                options: vec!["Confirm all listed targets".into(), "Cancel".into()],
                affected_keys: keys.clone(),
                base_revision: project.revision.clone(),
                context_hash: ctx.context_hash.clone(),
            }),
            TargetScope::GeneratorRule {
                rule_key,
                affected_summary,
                confirmed: false,
            } => Some(crate::protocol::ClarificationQuestion {
                question_id: format!("clarify-{job_id}"),
                prompt: format!(
                    "Confirm applying generator rule `{}` in {} ({affected_summary})?",
                    rule_key.canonical(),
                    page_or_scene
                ),
                options: vec!["Confirm generator rule".into(), "Cancel".into()],
                affected_keys: vec![rule_key.clone()],
                base_revision: project.revision.clone(),
                context_hash: ctx.context_hash.clone(),
            }),
            TargetScope::ProjectWide { confirmed: false } => {
                Some(crate::protocol::ClarificationQuestion {
                    question_id: format!("clarify-{job_id}"),
                    prompt: format!(
                        "Confirm project-wide changes triggered from {}?",
                        page_or_scene
                    ),
                    options: vec!["Confirm project-wide edit".into(), "Cancel".into()],
                    affected_keys: Vec::new(),
                    base_revision: project.revision.clone(),
                    context_hash: ctx.context_hash.clone(),
                })
            }
            _ => None,
        };

        if let Some(q) = clarify_question {
            record.pending_scope = Some(scope);
            record.state = JobState::NeedsClarification(q);
            self.persist_job(&project.roots.root, &record)?;
            self.jobs.insert(job_id.clone(), record.clone());
            return Ok(AsyncJobPreparation::Immediate(Box::new(JobSubmission {
                job_id,
                state: record.state,
                observation: None,
                stream_events: Vec::new(),
            })));
        }

        record.state = JobState::Planning;
        self.persist_job(&project.roots.root, &record)?;
        self.jobs.insert(job_id.clone(), record.clone());
        Ok(AsyncJobPreparation::Ready {
            job_id,
            ctx: Box::new(ctx),
            record: Box::new(record),
            cancel,
            prompt: user_prompt.to_string(),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stage_provider_reply(
        &mut self,
        project: &ForgeProject,
        registry: &OwnerRegistry,
        mut record: JobRecord,
        ctx: &ContextSnapshot,
        cancel: &CancelToken,
        provider_name: &str,
        reply_res: Result<ProviderReply, AgentError>,
        stream_events: Vec<StreamEvent>,
    ) -> Result<JobSubmission, AgentError> {
        let active = self
            .jobs
            .get(&record.job_id)
            .ok_or_else(|| AgentError::JobNotFound(record.job_id.clone()))?;
        if active.state != JobState::Planning
            || active.base_revision != record.base_revision
            || record.job_id != ctx.request_id
            || active.context_hash != record.context_hash
            || self
                .cancel_tokens
                .get(&record.job_id)
                .is_none_or(CancelToken::is_cancelled)
        {
            return Err(AgentError::ScopeViolation(
                "Job is no longer active or its identity changed.".into(),
            ));
        }
        // A retry has new diagnostics but must retain the original scope and selection.
        let initial = self.build_context(
            project,
            &record.job_id,
            &ctx.page_or_scene,
            ctx.selection.clone(),
            ctx.scope.clone(),
            Vec::new(),
            ctx.confirmed_preferences.clone(),
        );
        if record.base_revision.seq != project.revision.seq
            || record.base_revision.content_digest() != project.revision.content_digest()
            || initial.context_hash != active.context_hash
        {
            record.state = JobState::Failed("stale project revision before staging".into());
            self.persist_job(&project.roots.root, &record)?;
            self.jobs.insert(record.job_id.clone(), record.clone());
            return Err(AgentError::StaleContext {
                expected_seq: record.base_revision.seq,
                actual_seq: project.revision.seq,
                expected_hash: record.context_hash,
                actual_hash: project.revision.content_digest(),
            });
        }
        record.context_hash = ctx.context_hash.clone();
        match self.stage_single_reply(
            project,
            registry,
            cancel,
            &mut record,
            ctx,
            provider_name,
            0,
            reply_res,
            stream_events,
        )? {
            Ok(sub) => Ok(sub),
            Err(diags) => {
                record.state = JobState::Failed("compile/verify failed".into());
                self.persist_job(&project.roots.root, &record)?;
                self.jobs.insert(record.job_id.clone(), record);
                Err(AgentError::CompileFailed {
                    attempts: 1,
                    diagnostics: diags,
                })
            }
        }
    }

    /// Runs the Planning -> Validating -> PreviewReady pipeline with bounded
    /// self-repair, never mutating the authoritative project root prior to user accept.
    #[allow(clippy::too_many_arguments)]
    pub fn submit_and_prepare(
        &mut self,
        project: &ForgeProject,
        provider: &dyn AgentPort,
        registry: &OwnerRegistry,
        page_or_scene: &str,
        selection: Option<Selection>,
        scope: TargetScope,
        user_prompt: &str,
        confirmed_preferences: Vec<String>,
    ) -> Result<JobSubmission, AgentError> {
        match self.prepare_async_prompt(
            project,
            page_or_scene,
            selection.clone(),
            scope.clone(),
            user_prompt,
            confirmed_preferences.clone(),
        )? {
            AsyncJobPreparation::Immediate(sub) => Ok(*sub),
            AsyncJobPreparation::Ready {
                record,
                cancel,
                prompt,
                ..
            } => self.drive_planning_loop(
                project,
                provider,
                registry,
                &cancel,
                *record,
                page_or_scene,
                selection,
                scope,
                &prompt,
                confirmed_preferences,
            ),
        }
    }

    pub fn answer_clarification(
        &mut self,
        project: &ForgeProject,
        provider: &dyn AgentPort,
        registry: &OwnerRegistry,
        job_id: &str,
        answer: &ClarificationAnswer,
    ) -> Result<JobSubmission, AgentError> {
        let mut record = self
            .jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| AgentError::JobNotFound(job_id.to_string()))?;

        if answer.project_id != project.revision.project_id
            || answer.base_revision.seq != project.revision.seq
            || answer.base_revision.content_digest() != project.revision.content_digest()
        {
            return Err(AgentError::StaleClarification);
        }

        let JobState::NeedsClarification(ref q) = record.state else {
            return Err(AgentError::ScopeViolation(
                "job is not awaiting clarification".into(),
            ));
        };
        if q.question_id != answer.question_id
            || q.base_revision != project.revision
            || record.base_revision != project.revision
            || q.context_hash != record.context_hash
        {
            return Err(AgentError::StaleClarification);
        }
        // A matching (possibly empty) set identifies the question. It does
        // not grant permission if the user cancelled or left the answer blank.
        let response = answer.response_text.trim().to_ascii_lowercase();
        let confirmation = match record.pending_scope.as_ref() {
            Some(TargetScope::ProjectWide { confirmed: false }) => {
                Some("confirm project-wide edit")
            }
            Some(TargetScope::GeneratorRule {
                confirmed: false, ..
            }) => Some("confirm generator rule"),
            Some(TargetScope::ExplicitCollection {
                confirmed: false, ..
            }) => Some("confirm all listed targets"),
            _ => None,
        };
        if let Some(expected) = confirmation {
            let positive = response == expected
                || matches!(response.as_str(), "yes" | "confirm" | "确认" | "同意")
                || (expected == "confirm generator rule" && response == "confirm rule")
                || (expected == "confirm all listed targets"
                    && q.affected_keys.len() == 2
                    && response == "confirmed both");
            if !positive {
                return Err(AgentError::ScopeViolation(
                    "Explicit confirmation required.".into(),
                ));
            }
        }
        let agreed: BTreeSet<_> = answer.confirmed_keys.iter().collect();
        if agreed != q.affected_keys.iter().collect::<BTreeSet<_>>() {
            return Err(AgentError::ScopeViolation(
                "Confirmation must match the displayed targets.".into(),
            ));
        }

        let confirmed_scope = match record.pending_scope.take() {
            Some(TargetScope::GeneratorRule {
                rule_key,
                affected_summary,
                ..
            }) => TargetScope::GeneratorRule {
                rule_key,
                affected_summary,
                confirmed: true,
            },
            Some(TargetScope::ProjectWide { .. }) => TargetScope::ProjectWide { confirmed: true },
            Some(TargetScope::ExplicitCollection { keys, .. }) => TargetScope::ExplicitCollection {
                keys,
                confirmed: true,
            },
            Some(scope) => scope,
            None => return Err(AgentError::StaleClarification),
        };
        let cancel = self.cancel_tokens.get(job_id).cloned().unwrap_or_default();
        let prompt = format!(
            "{}\nClarification confirmed: {}",
            record.prompt, answer.response_text
        );
        record.state = JobState::Planning;

        self.drive_planning_loop(
            project,
            provider,
            registry,
            &cancel,
            record,
            "clarified",
            None,
            confirmed_scope,
            &prompt,
            Vec::new(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn drive_planning_loop(
        &mut self,
        project: &ForgeProject,
        provider: &dyn AgentPort,
        registry: &OwnerRegistry,
        cancel: &CancelToken,
        mut record: JobRecord,
        page_or_scene: &str,
        selection: Option<Selection>,
        scope: TargetScope,
        user_prompt: &str,
        confirmed_preferences: Vec<String>,
    ) -> Result<JobSubmission, AgentError> {
        let mut stream_events = Vec::new();
        let mut current_diags: Vec<SourceDiagnostic> = Vec::new();

        for attempt in 0..=self.max_repair_attempts {
            if cancel.is_cancelled() {
                record.state = JobState::Cancelled;
                self.persist_job(&project.roots.root, &record)?;
                self.jobs.insert(record.job_id.clone(), record);
                return Err(AgentError::Cancelled("cancelled before planning".into()));
            }

            record.state = JobState::Planning;
            record.repair_attempts = attempt;
            let ctx = self.build_context(
                project,
                &record.job_id,
                page_or_scene,
                selection.clone(),
                scope.clone(),
                current_diags.clone(),
                confirmed_preferences.clone(),
            );
            record.context_hash = ctx.context_hash.clone();

            let reply_res =
                provider.propose(&record.job_id, &ctx, user_prompt, cancel, &mut |ev| {
                    stream_events.push(ev)
                });
            match self.stage_single_reply(
                project,
                registry,
                cancel,
                &mut record,
                &ctx,
                provider.name(),
                attempt,
                reply_res,
                std::mem::take(&mut stream_events),
            )? {
                Ok(sub) => return Ok(sub),
                Err(diags) => {
                    if attempt < self.max_repair_attempts {
                        current_diags = diags;
                        continue;
                    }
                    record.state =
                        JobState::Failed("compile/verify failed after repair budget".into());
                    self.persist_job(&project.roots.root, &record)?;
                    self.jobs.insert(record.job_id.clone(), record);
                    return Err(AgentError::CompileFailed {
                        attempts: attempt + 1,
                        diagnostics: diags,
                    });
                }
            }
        }

        Err(AgentError::CompileFailed {
            attempts: self.max_repair_attempts + 1,
            diagnostics: current_diags,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn stage_single_reply(
        &mut self,
        project: &ForgeProject,
        registry: &OwnerRegistry,
        cancel: &CancelToken,
        record: &mut JobRecord,
        ctx: &ContextSnapshot,
        provider_name: &str,
        attempt: u32,
        reply_res: Result<ProviderReply, AgentError>,
        stream_events: Vec<StreamEvent>,
    ) -> Result<Result<JobSubmission, Vec<SourceDiagnostic>>, AgentError> {
        let reply = match reply_res {
            Ok(r) => {
                record.tool_records.push(ToolRecord {
                    tool_name: provider_name.into(),
                    ok: true,
                    summary: format!("attempt {attempt} returned response"),
                });
                r
            }
            Err(e) => {
                let msg = self.redact(&e.to_string());
                record.tool_records.push(ToolRecord {
                    tool_name: provider_name.into(),
                    ok: false,
                    summary: msg.clone(),
                });
                record.state = JobState::Failed(msg);
                self.persist_job(&project.roots.root, record)?;
                self.jobs.insert(record.job_id.clone(), record.clone());
                return Err(e);
            }
        };

        if cancel.is_cancelled() {
            record.state = JobState::Cancelled;
            self.persist_job(&project.roots.root, record)?;
            self.jobs.insert(record.job_id.clone(), record.clone());
            return Err(AgentError::Cancelled("cancelled during stream".into()));
        }

        let proposal = match reply {
            ProviderReply::Cancelled => {
                record.state = JobState::Cancelled;
                self.persist_job(&project.roots.root, record)?;
                self.jobs.insert(record.job_id.clone(), record.clone());
                return Err(AgentError::Cancelled("provider cancelled".into()));
            }
            ProviderReply::Clarify(mut q) => {
                q.base_revision = project.revision.clone();
                q.context_hash = ctx.context_hash.clone();
                record.pending_scope = Some(ctx.scope.clone());
                record.state = JobState::NeedsClarification(q);
                self.persist_job(&project.roots.root, record)?;
                let st = record.state.clone();
                let jid = record.job_id.clone();
                self.jobs.insert(jid.clone(), record.clone());
                return Ok(Ok(JobSubmission {
                    job_id: jid,
                    state: st,
                    observation: None,
                    stream_events,
                }));
            }
            ProviderReply::Proposed(p) => p,
        };

        record.state = JobState::Proposed;
        record.proposal = Some(proposal.clone());

        let changeset = match validate_proposal(
            &project.roots.root,
            &project.revision,
            &project.source_files,
            &project.source_index,
            ctx,
            &proposal,
            &self.policy,
        ) {
            Ok(cs) => cs,
            Err(e) => {
                let msg = self.redact(&e.to_string());
                record.tool_records.push(ToolRecord {
                    tool_name: "policy_gate".into(),
                    ok: false,
                    summary: msg.clone(),
                });
                record.state = JobState::Failed(msg);
                self.persist_job(&project.roots.root, record)?;
                self.jobs.insert(record.job_id.clone(), record.clone());
                return Err(e);
            }
        };

        record.state = JobState::Validating;
        let candidate_files = project.preview_files_for_changeset(&changeset)?;
        if let Err(diags) = LanguagePort::verify_project(&candidate_files) {
            record.diagnostics = diags.clone();
            record.tool_records.push(ToolRecord {
                tool_name: "verify_compile".into(),
                ok: false,
                summary: format!("{} diagnostic(s)", diags.len()),
            });
            return Ok(Err(diags));
        }

        if cancel.is_cancelled() {
            record.state = JobState::Cancelled;
            self.persist_job(&project.roots.root, record)?;
            self.jobs.insert(record.job_id.clone(), record.clone());
            return Err(AgentError::Cancelled("cancelled before preview".into()));
        }

        let mut candidate_assets = project.asset_files.clone();
        for asset in &changeset.assets {
            candidate_assets.insert(asset.rel_path.clone(), asset.new_bytes.clone());
        }
        let mut preview = PreviewSession::start(
            PreviewRequest {
                project_id: project.revision.project_id.clone(),
                revision_seq: project.revision.seq,
                candidate_files,
                candidate_assets,
                grants: PreviewGrants::default_minimal(),
                viewport: ViewportTransform::default(),
            },
            Some(registry.clone()),
        )?;
        let initial_observation = preview.observe()?;

        if cancel.is_cancelled() {
            preview.close();
            record.state = JobState::Cancelled;
            self.persist_job(&project.roots.root, record)?;
            self.jobs.insert(record.job_id.clone(), record.clone());
            return Err(AgentError::Cancelled("cancelled during preview".into()));
        }

        record.state = JobState::PreviewReady;
        record.tool_records.push(ToolRecord {
            tool_name: "run_isolated_preview".into(),
            ok: true,
            summary: format!("session {} ready", preview.session_id),
        });
        self.persist_job(&project.roots.root, record)?;

        let jid = record.job_id.clone();
        self.jobs.insert(jid.clone(), record.clone());
        self.active_candidates.insert(
            jid.clone(),
            CandidateOutcome {
                job_id: jid.clone(),
                proposal,
                changeset,
                preview,
                initial_observation: initial_observation.clone(),
            },
        );

        Ok(Ok(JobSubmission {
            job_id: jid,
            state: JobState::PreviewReady,
            observation: Some(initial_observation),
            stream_events,
        }))
    }

    pub fn accept_job(
        &mut self,
        project: &mut ForgeProject,
        job_id: &str,
        fault: Option<PublishFault>,
    ) -> Result<ProjectRevision, AgentError> {
        self.accept_job_with_applier(project, job_id, |proj, changeset| {
            let rev = proj.apply_changeset(&changeset, fault)?;
            Ok((true, rev))
        })
    }

    pub fn accept_job_with_applier<F, R>(
        &mut self,
        project: &mut ForgeProject,
        job_id: &str,
        applier: F,
    ) -> Result<R, AgentError>
    where
        F: FnOnce(&mut ForgeProject, Changeset) -> Result<(bool, R), AgentError>,
    {
        let mut record = self
            .jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| AgentError::JobNotFound(job_id.to_string()))?;

        if record.state == JobState::Cancelled {
            return Err(AgentError::Cancelled(job_id.to_string()));
        }
        if record.state == JobState::Applied {
            return Err(AgentError::AlreadyApplied(job_id.to_string()));
        }

        let Some(mut cand) = self.active_candidates.remove(job_id) else {
            return Err(AgentError::JobNotFound(job_id.to_string()));
        };

        // Re-verify live project revision & context before publishing!
        if cand.changeset.base_revision.seq != project.revision.seq
            || cand.changeset.base_revision.content_digest() != project.revision.content_digest()
        {
            cand.preview.close();
            record.state = JobState::Failed("stale project revision at accept".into());
            self.persist_job(&project.roots.root, &record)?;
            self.jobs.insert(job_id.to_string(), record);
            return Err(AgentError::StaleContext {
                expected_seq: cand.changeset.base_revision.seq,
                actual_seq: project.revision.seq,
                expected_hash: cand.proposal.context_hash,
                actual_hash: project.revision.content_digest(),
            });
        }

        cand.preview.close();
        match applier(project, cand.changeset) {
            Ok((applied, out)) => {
                if applied {
                    record.state = JobState::Applied;
                }
                self.persist_job(&project.roots.root, &record)?;
                self.jobs.insert(job_id.to_string(), record);
                Ok(out)
            }
            Err(e) => {
                let msg = self.redact(&e.to_string());
                record.state = JobState::Failed(msg);
                self.persist_job(&project.roots.root, &record)?;
                self.jobs.insert(job_id.to_string(), record);
                Err(e)
            }
        }
    }

    pub fn reject_job(&mut self, root: &Path, job_id: &str) -> Result<(), AgentError> {
        let mut record = self
            .jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| AgentError::JobNotFound(job_id.to_string()))?;
        if record.state == JobState::Applied {
            return Err(AgentError::AlreadyApplied(job_id.to_string()));
        }
        if let Some(mut cand) = self.active_candidates.remove(job_id) {
            cand.preview.close();
        }
        record.state = JobState::Rejected;
        self.persist_job(root, &record)?;
        self.jobs.insert(job_id.to_string(), record);
        Ok(())
    }

    pub fn cancel_job(&mut self, root: &Path, job_id: &str) -> Result<(), AgentError> {
        let mut record = self
            .jobs
            .get(job_id)
            .cloned()
            .ok_or_else(|| AgentError::JobNotFound(job_id.to_string()))?;
        if record.state == JobState::Applied {
            return Err(AgentError::AlreadyApplied(job_id.to_string()));
        }
        if let Some(tok) = self.cancel_tokens.get(job_id) {
            tok.cancel();
        }
        if let Some(mut cand) = self.active_candidates.remove(job_id) {
            cand.preview.close();
        }
        record.state = JobState::Cancelled;
        self.persist_job(root, &record)?;
        self.jobs.insert(job_id.to_string(), record);
        Ok(())
    }

    pub fn load_persisted_job(root: &Path, job_id: &str) -> Result<JobRecord, AgentError> {
        let path = forge_dir(root).join("jobs").join(format!("{job_id}.json"));
        let bytes = fs::read(path)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn persist_job(&self, root: &Path, record: &JobRecord) -> Result<(), AgentError> {
        let dir = forge_dir(root).join("jobs");
        fs::create_dir_all(&dir)?;
        let json = serde_json::to_string_pretty(record)?;
        let safe = self.redact(&json);
        fs::write(dir.join(format!("{}.json", record.job_id)), safe)?;
        Ok(())
    }
}
