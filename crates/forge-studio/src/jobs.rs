//! Background worker manager for non-blocking AI proposals, prototype trial generation,
//! and standalone `.exe` bundle exports with real [`CancelToken`] cancellation.

use forge_agent::{
    validate_proposal, AgentError, AgentPort, CancelToken, ContentBlockDelta, ContextSnapshot,
    JobRecord, ProposalPolicy, ProviderReply, StreamEvent,
};
use forge_app::prototype::{PrototypeAsyncPrep, PrototypeCoordinator};
use forge_app::PrototypeKind;
use forge_outputs::{
    build_standalone_bundle_cancellable, OutputError, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{Changeset, ProjectRevision, SourceIndex};
use forge_runtime::{LanguagePort, SourceDiagnostic};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundJobKind {
    AiProposal,
    CreatePrototypeTrial,
    BuildStandaloneBundle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobProgress {
    pub job_id: String,
    pub kind: BackgroundJobKind,
    pub stage: String,
    pub stream_chars: usize,
    pub preview_text: String,
}

pub struct AiProposalFinished {
    pub job_id: String,
    pub submitted_revision_seq: u64,
    pub provider_name: String,
    pub record: JobRecord,
    pub ctx: ContextSnapshot,
    pub cancel: CancelToken,
    pub reply: Result<ProviderReply, AgentError>,
    pub stream_events: Vec<StreamEvent>,
}

pub struct PrototypeTrialFinished {
    pub job_id: String,
    pub prep: PrototypeAsyncPrep,
    pub provider: Arc<dyn AgentPort>,
    pub kind: PrototypeKind,
    pub slug: String,
    pub prompt: String,
    pub cancel: CancelToken,
    pub reply: Result<ProviderReply, AgentError>,
}

pub enum JobEvent {
    Progress(JobProgress),
    AiProposalFinished(Box<AiProposalFinished>),
    PrototypeTrialFinished(Box<PrototypeTrialFinished>),
    BundleFinished {
        job_id: String,
        bundle_root: PathBuf,
        result: Box<Result<StandaloneBundleManifest, String>>,
    },
    Cancelled {
        job_id: String,
        kind: BackgroundJobKind,
    },
}

enum RawWorkerMsg {
    Progress(JobProgress),
    AiProposalFinished(Box<AiProposalFinished>),
    PrototypeTrialFinished(Box<PrototypeTrialFinished>),
    BundleFinished {
        job_id: String,
        bundle_root: PathBuf,
        cancelled: bool,
        result: Box<Result<StandaloneBundleManifest, String>>,
    },
}

struct ActiveJob {
    job_id: String,
    kind: BackgroundJobKind,
    cancel: CancelToken,
    cancelled_locally: bool,
    handle: Option<JoinHandle<()>>,
}

pub struct BackgroundJobManager {
    tx: Sender<RawWorkerMsg>,
    rx: Receiver<RawWorkerMsg>,
    active: Vec<ActiveJob>,
    next_seq: u64,
}

impl Default for BackgroundJobManager {
    fn default() -> Self {
        Self::new()
    }
}

impl BackgroundJobManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            active: Vec::new(),
            next_seq: 1,
        }
    }

    pub fn has_active(&self) -> bool {
        !self.active.is_empty()
    }

    pub fn has_active_kind(&self, kind: BackgroundJobKind) -> bool {
        self.active.iter().any(|j| j.kind == kind)
    }

    pub fn active_cancel_token(&self, kind: BackgroundJobKind) -> Option<CancelToken> {
        self.active
            .iter()
            .rev()
            .find(|j| j.kind == kind)
            .map(|j| j.cancel.clone())
    }

    pub fn cancel_kind(&mut self, kind: BackgroundJobKind) -> Vec<String> {
        let mut ids = Vec::new();
        for job in &mut self.active {
            if job.kind == kind {
                job.cancel.cancel();
                job.cancelled_locally = true;
                ids.push(job.job_id.clone());
            }
        }
        ids
    }

    pub fn cancel_all(&mut self) {
        for job in &mut self.active {
            job.cancel.cancel();
            job.cancelled_locally = true;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_ai_proposal(
        &mut self,
        job_id: String,
        submitted_revision_seq: u64,
        provider: Arc<dyn AgentPort>,
        mut record: JobRecord,
        ctx: ContextSnapshot,
        prompt: String,
        cancel: CancelToken,
        project_root: PathBuf,
        current_files: BTreeMap<String, String>,
        base_revision: ProjectRevision,
        policy: ProposalPolicy,
        max_repair_attempts: u32,
    ) -> String {
        // Supersede any stale in-flight AI proposal automatically.
        let _ = self.cancel_kind(BackgroundJobKind::AiProposal);
        let tx = self.tx.clone();
        let jid = job_id.clone();
        let worker_cancel = cancel.clone();
        let handle = thread::Builder::new()
            .name(format!("autoforge-ai-{job_id}"))
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || {
                let base_index =
                    SourceIndex::build(&ctx.project_id, base_revision.seq, &current_files).ok();
                let mut stream_events = Vec::new();
                let mut stream_chars = 0usize;
                let mut preview_text = String::new();
                let mut current_diags: Vec<SourceDiagnostic> = Vec::new();
                let mut final_ctx = ctx.clone();
                let mut final_reply: Result<ProviderReply, AgentError> =
                    Err(AgentError::Cancelled("not executed".into()));

                for attempt in 0..=max_repair_attempts {
                    if worker_cancel.is_cancelled() {
                        final_reply = Ok(ProviderReply::Cancelled);
                        break;
                    }
                    record.repair_attempts = attempt;
                    let attempt_ctx = if attempt == 0 {
                        ctx.clone()
                    } else {
                        ContextSnapshot::build(
                            &ctx.project_id,
                            base_revision.clone(),
                            &jid,
                            &ctx.page_or_scene,
                            ctx.selection.clone(),
                            ctx.scope.clone(),
                            &ctx.authorized_files,
                            current_diags.clone(),
                            ctx.confirmed_preferences.clone(),
                        )
                    };
                    final_ctx = attempt_ctx.clone();
                    let initial_stage = if attempt == 0 {
                        format!("Contacting {}", provider.name())
                    } else {
                        format!("Auto-repairing ({attempt}/{max_repair_attempts})...")
                    };
                    let _ = tx.send(RawWorkerMsg::Progress(JobProgress {
                        job_id: jid.clone(),
                        kind: BackgroundJobKind::AiProposal,
                        stage: initial_stage,
                        stream_chars,
                        preview_text: preview_text.clone(),
                    }));

                    let reply = provider.propose(
                        &jid,
                        &attempt_ctx,
                        &prompt,
                        &worker_cancel,
                        &mut |ev| {
                            update_stream_metrics(&ev, &mut stream_chars, &mut preview_text);
                            stream_events.push(ev.clone());
                            let stage = match &ev {
                                StreamEvent::MessageStart { .. } => {
                                    if attempt == 0 {
                                        "Streaming response".to_string()
                                    } else {
                                        format!(
                                            "Auto-repairing {attempt}/{max_repair_attempts}"
                                        )
                                    }
                                }
                                StreamEvent::ContentBlockDelta { delta, .. } => match delta {
                                    ContentBlockDelta::ThinkingDelta { .. } => {
                                        "Thinking...".to_string()
                                    }
                                    ContentBlockDelta::TextDelta { .. }
                                    | ContentBlockDelta::InputJsonDelta { .. } => {
                                        if attempt == 0 {
                                            format!("Streaming ({stream_chars} chars)")
                                        } else {
                                            format!(
                                                "Auto-repairing {attempt}/{max_repair_attempts} ({stream_chars} chars)"
                                            )
                                        }
                                    }
                                },
                                StreamEvent::MessageDelta { .. } => {
                                    "Finishing response".to_string()
                                }
                                StreamEvent::MessageStop => "Verifying syntax".to_string(),
                                StreamEvent::Error { message } => {
                                    format!("Stream error: {message}")
                                }
                            };
                            let _ = tx.send(RawWorkerMsg::Progress(JobProgress {
                                job_id: jid.clone(),
                                kind: BackgroundJobKind::AiProposal,
                                stage,
                                stream_chars,
                                preview_text: preview_text.clone(),
                            }));
                        },
                    );

                    if worker_cancel.is_cancelled() {
                        final_reply = Ok(ProviderReply::Cancelled);
                        break;
                    }

                    let mut prop = match reply {
                        Ok(ProviderReply::Proposed(p)) => p,
                        Ok(other) => {
                            final_reply = Ok(other);
                            break;
                        }
                        Err(AgentError::ProviderError(msg))
                            if attempt < max_repair_attempts
                                && (msg.contains("JSON") || msg.contains("json")) =>
                        {
                            current_diags = vec![SourceDiagnostic {
                                rel_path: "src/front/app.at".into(),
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
                        Err(e) => {
                            final_reply = Err(e);
                            break;
                        }
                    };

                    if attempt > 0 {
                        prop.base_revision = base_revision.clone();
                        prop.context_hash = attempt_ctx.context_hash.clone();
                    }

                    let Some(ref idx) = base_index else {
                        final_reply = Ok(ProviderReply::Proposed(prop));
                        break;
                    };
                    let cs: Changeset = match validate_proposal(
                        &project_root,
                        &base_revision,
                        &current_files,
                        idx,
                        &attempt_ctx,
                        &prop,
                        &policy,
                    ) {
                        Ok(cs) => cs,
                        Err(AgentError::ScopeViolation(msg)) if attempt < max_repair_attempts => {
                            current_diags = vec![SourceDiagnostic {
                                rel_path: "src/front/app.at".into(),
                                stage: "scope".into(),
                                code: "forge.scope".into(),
                                start: 0,
                                end: 0,
                                message: msg,
                            }];
                            continue;
                        }
                        Err(e) => {
                            final_reply = Err(e);
                            break;
                        }
                    };

                    let mut merged = current_files.clone();
                    for edit in &cs.edits {
                        if edit.rel_path.ends_with(".at") {
                            if let Ok(text) = std::str::from_utf8(&edit.new_bytes) {
                                merged.insert(edit.rel_path.clone(), text.to_string());
                            }
                        }
                    }

                    let _ = tx.send(RawWorkerMsg::Progress(JobProgress {
                        job_id: jid.clone(),
                        kind: BackgroundJobKind::AiProposal,
                        stage: format!("Compiling check (attempt {})", attempt + 1),
                        stream_chars,
                        preview_text: preview_text.clone(),
                    }));

                    match LanguagePort::verify_project(&merged) {
                        Ok(_) => {
                            final_reply = Ok(ProviderReply::Proposed(prop));
                            break;
                        }
                        Err(diags) if attempt < max_repair_attempts => {
                            current_diags = diags;
                            continue;
                        }
                        Err(_) => {
                            final_reply = Ok(ProviderReply::Proposed(prop));
                            break;
                        }
                    }
                }

                let _ = tx.send(RawWorkerMsg::AiProposalFinished(Box::new(
                    AiProposalFinished {
                        job_id: jid,
                        submitted_revision_seq,
                        provider_name: provider.name().to_string(),
                        record,
                        ctx: final_ctx,
                        cancel: worker_cancel,
                        reply: final_reply,
                        stream_events,
                    },
                )));
            })
            .expect("spawn ai proposal worker");

        self.active.push(ActiveJob {
            job_id: job_id.clone(),
            kind: BackgroundJobKind::AiProposal,
            cancel,
            cancelled_locally: false,
            handle: Some(handle),
        });
        job_id
    }

    pub fn spawn_prototype_trial(
        &mut self,
        prep: PrototypeAsyncPrep,
        provider: Arc<dyn AgentPort>,
        kind: PrototypeKind,
        slug: String,
        prompt: String,
        cancel: CancelToken,
    ) -> String {
        let _ = self.cancel_kind(BackgroundJobKind::CreatePrototypeTrial);
        let job_id = prep.req.request_id.clone();
        let tx = self.tx.clone();
        let jid = job_id.clone();
        let worker_cancel = cancel.clone();
        let prov_clone = Arc::clone(&provider);

        let handle = thread::Builder::new()
            .name(format!("autoforge-proto-{job_id}"))
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || {
                let _ = tx.send(RawWorkerMsg::Progress(JobProgress {
                    job_id: jid.clone(),
                    kind: BackgroundJobKind::CreatePrototypeTrial,
                    stage: format!("Generating {} prototype", kind.as_str()),
                    stream_chars: 0,
                    preview_text: String::new(),
                }));

                let reply = PrototypeCoordinator::run_offthread_propose_with_repair(
                    &prep,
                    prov_clone.as_ref(),
                    &worker_cancel,
                    &mut |stage, stream_chars, preview_text| {
                        let _ = tx.send(RawWorkerMsg::Progress(JobProgress {
                            job_id: jid.clone(),
                            kind: BackgroundJobKind::CreatePrototypeTrial,
                            stage,
                            stream_chars,
                            preview_text,
                        }));
                    },
                );

                let _ = tx.send(RawWorkerMsg::PrototypeTrialFinished(Box::new(
                    PrototypeTrialFinished {
                        job_id: jid,
                        prep,
                        provider: prov_clone,
                        kind,
                        slug,
                        prompt,
                        cancel: worker_cancel,
                        reply,
                    },
                )));
            })
            .expect("spawn prototype trial worker");

        self.active.push(ActiveJob {
            job_id: job_id.clone(),
            kind: BackgroundJobKind::CreatePrototypeTrial,
            cancel,
            cancelled_locally: false,
            handle: Some(handle),
        });
        job_id
    }

    pub fn spawn_bundle_export(
        &mut self,
        req: StandaloneBundleRequest,
        stage_dir: crate::export_modal::StageDirGuard,
    ) -> String {
        let _ = self.cancel_kind(BackgroundJobKind::BuildStandaloneBundle);
        let job_id = format!("bundle-{}", self.next_seq);
        self.next_seq += 1;
        let cancel = CancelToken::new();
        let worker_cancel = cancel.clone();
        let tx = self.tx.clone();
        let jid = job_id.clone();

        let handle = thread::Builder::new()
            .name(format!("autoforge-export-{job_id}"))
            .stack_size(WORKER_STACK_BYTES)
            .spawn(move || {
                let _ = tx.send(RawWorkerMsg::Progress(JobProgress {
                    job_id: jid.clone(),
                    kind: BackgroundJobKind::BuildStandaloneBundle,
                    stage: "Compiling & staging bundle".to_string(),
                    stream_chars: 0,
                    preview_text: req.product_name.clone(),
                }));

                let result =
                    build_standalone_bundle_cancellable(&req, || worker_cancel.is_cancelled());
                drop(stage_dir);

                let _ = tx.send(RawWorkerMsg::BundleFinished {
                    job_id: jid,
                    bundle_root: req.bundle_root,
                    cancelled: matches!(result, Err(OutputError::Cancelled)),
                    result: Box::new(result.map_err(|e| e.to_string())),
                });
            })
            .expect("spawn bundle export worker");

        self.active.push(ActiveJob {
            job_id: job_id.clone(),
            kind: BackgroundJobKind::BuildStandaloneBundle,
            cancel,
            cancelled_locally: false,
            handle: Some(handle),
        });
        job_id
    }

    pub fn poll(&mut self) -> Vec<JobEvent> {
        let mut out = Vec::new();
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                RawWorkerMsg::Progress(p) => {
                    let is_cancelled = self
                        .active
                        .iter()
                        .find(|j| j.job_id == p.job_id)
                        .is_some_and(|j| j.cancelled_locally || j.cancel.is_cancelled());
                    if !is_cancelled {
                        out.push(JobEvent::Progress(p));
                    }
                }
                RawWorkerMsg::AiProposalFinished(payload) => {
                    let was_cancelled =
                        self.finish_active(&payload.job_id) || payload.cancel.is_cancelled();
                    if was_cancelled || matches!(payload.reply, Ok(ProviderReply::Cancelled)) {
                        out.push(JobEvent::Cancelled {
                            job_id: payload.job_id,
                            kind: BackgroundJobKind::AiProposal,
                        });
                    } else {
                        out.push(JobEvent::AiProposalFinished(payload));
                    }
                }
                RawWorkerMsg::PrototypeTrialFinished(payload) => {
                    let was_cancelled =
                        self.finish_active(&payload.job_id) || payload.cancel.is_cancelled();
                    if was_cancelled || matches!(payload.reply, Ok(ProviderReply::Cancelled)) {
                        out.push(JobEvent::Cancelled {
                            job_id: payload.job_id,
                            kind: BackgroundJobKind::CreatePrototypeTrial,
                        });
                    } else {
                        out.push(JobEvent::PrototypeTrialFinished(payload));
                    }
                }
                RawWorkerMsg::BundleFinished {
                    job_id,
                    bundle_root,
                    cancelled,
                    result,
                } => {
                    // A late click cannot unpublish an already committed export.
                    self.finish_active(&job_id);
                    if cancelled {
                        out.push(JobEvent::Cancelled {
                            job_id,
                            kind: BackgroundJobKind::BuildStandaloneBundle,
                        });
                    } else {
                        out.push(JobEvent::BundleFinished {
                            job_id,
                            bundle_root,
                            result,
                        });
                    }
                }
            }
        }
        out
    }

    /// Block deterministically in headless tests until all active background jobs settle or `timeout` elapses.
    pub fn wait_active_jobs_for_test(&mut self, timeout: Duration) -> Vec<JobEvent> {
        let deadline = Instant::now() + timeout;
        let mut collected = Vec::new();
        loop {
            collected.extend(self.poll());
            if !self.has_active() || Instant::now() >= deadline {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        collected.extend(self.poll());
        collected
    }

    fn finish_active(&mut self, job_id: &str) -> bool {
        if let Some(pos) = self.active.iter().position(|j| j.job_id == job_id) {
            let mut job = self.active.remove(pos);
            let cancelled = job.cancelled_locally || job.cancel.is_cancelled();
            if let Some(handle) = job.handle.take() {
                let _ = handle.join();
            }
            cancelled
        } else {
            false
        }
    }
}

impl Drop for BackgroundJobManager {
    fn drop(&mut self) {
        self.cancel_all();
        for mut job in self.active.drain(..) {
            if let Some(handle) = job.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

fn update_stream_metrics(ev: &StreamEvent, stream_chars: &mut usize, preview_text: &mut String) {
    let delta = match ev {
        StreamEvent::ContentBlockDelta { delta, .. } => match delta {
            ContentBlockDelta::TextDelta { text } => text.as_str(),
            ContentBlockDelta::InputJsonDelta { partial_json } => partial_json.as_str(),
            ContentBlockDelta::ThinkingDelta { thinking } => thinking.as_str(),
        },
        _ => return,
    };
    *stream_chars += delta.chars().count();
    preview_text.push_str(delta);
    const MAX_PREVIEW_BYTES: usize = 96;
    if preview_text.len() > MAX_PREVIEW_BYTES {
        let mut start = preview_text.len() - MAX_PREVIEW_BYTES;
        while start < preview_text.len() && !preview_text.is_char_boundary(start) {
            start += 1;
        }
        *preview_text = format!("...{}", &preview_text[start..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan043_late_cancel_keeps_the_commit_result() {
        let mut jobs = BackgroundJobManager::new();
        for cancelled in [false, true] {
            jobs.active.push(ActiveJob {
                job_id: "bundle".into(),
                kind: BackgroundJobKind::BuildStandaloneBundle,
                cancel: CancelToken::new(),
                cancelled_locally: false,
                handle: None,
            });
            jobs.tx
                .send(RawWorkerMsg::BundleFinished {
                    job_id: "bundle".into(),
                    bundle_root: PathBuf::from("output"),
                    cancelled,
                    result: Box::new(Err("commit failed".into())),
                })
                .unwrap();
            jobs.cancel_kind(BackgroundJobKind::BuildStandaloneBundle);
            let events = jobs.poll();
            if cancelled {
                assert!(matches!(events.as_slice(), [JobEvent::Cancelled { .. }]));
            } else {
                assert!(
                    matches!(events.as_slice(), [JobEvent::BundleFinished { result, .. }] if result.as_ref().as_ref().unwrap_err() == "commit failed")
                );
            }
        }
    }
}
