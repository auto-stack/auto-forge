use crate::mode::InteractionMode;
use crate::session::{ForgeAppError, ForgeAppSession};
use forge_agent::{
    AgentError, AgentOrchestrator, AgentPort, ClarificationAnswer, JobSubmission, TargetScope,
};
use forge_project::{ProjectRevision, PublishFault};
use forge_runtime::live::LiveAcceptOutcome;

fn map_agent_err(e: AgentError) -> ForgeAppError {
    match e {
        AgentError::Project(pe) => ForgeAppError::Project(pe),
        AgentError::Runtime(re) => ForgeAppError::Runtime(re),
        other => ForgeAppError::Runtime(forge_runtime::RuntimeError::Execution(other.to_string())),
    }
}

impl ForgeAppSession {
    pub fn submit_agent_prompt(
        &mut self,
        orchestrator: &mut AgentOrchestrator,
        provider: &dyn AgentPort,
        page_or_scene: &str,
        scope: TargetScope,
        prompt: &str,
        confirmed_preferences: Vec<String>,
    ) -> Result<JobSubmission, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let sel = self.selection.clone();
        orchestrator
            .submit_and_prepare(
                &self.project,
                provider,
                &self.registry,
                page_or_scene,
                sel,
                scope,
                prompt,
                confirmed_preferences,
            )
            .map_err(map_agent_err)
    }

    pub fn answer_agent_clarification(
        &mut self,
        orchestrator: &mut AgentOrchestrator,
        provider: &dyn AgentPort,
        job_id: &str,
        answer: &ClarificationAnswer,
    ) -> Result<JobSubmission, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        orchestrator
            .answer_clarification(&self.project, provider, &self.registry, job_id, answer)
            .map_err(map_agent_err)
    }

    pub fn accept_agent_job(
        &mut self,
        orchestrator: &mut AgentOrchestrator,
        job_id: &str,
        fault: Option<PublishFault>,
    ) -> Result<ProjectRevision, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let rev = orchestrator
            .accept_job(&mut self.project, job_id, fault)
            .map_err(map_agent_err)?;
        self.restart_live_session_public()?;
        Ok(rev)
    }

    /// Accepts a staged AI proposal while preserving compatible live state through `LiveEditSession`.
    pub fn accept_agent_job_live(
        &mut self,
        orchestrator: &mut AgentOrchestrator,
        job_id: &str,
        fault: Option<PublishFault>,
    ) -> Result<LiveAcceptOutcome, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let mut live_edit = self.live_edit.take();
        let res = orchestrator
            .accept_job_with_applier(&mut self.project, job_id, |proj, changeset| {
                if let Some(le) = live_edit.as_mut() {
                    let cand_files = proj
                        .preview_files_for_changeset(&changeset)
                        .map_err(AgentError::Project)?;
                    le.begin_candidate_preview(&cand_files, &proj.asset_files, false)
                        .map_err(|e| {
                            AgentError::Runtime(forge_runtime::RuntimeError::Execution(
                                e.to_string(),
                            ))
                        })?;
                    let outcome = le
                        .accept_preview_at_frame_boundary(proj, &changeset, fault)
                        .map_err(|e| {
                            AgentError::Runtime(forge_runtime::RuntimeError::Execution(
                                e.to_string(),
                            ))
                        })?;
                    let applied = matches!(outcome, LiveAcceptOutcome::Swapped { .. });
                    Ok((applied, (changeset, outcome)))
                } else {
                    let rev = proj.apply_changeset(&changeset, fault)?;
                    Ok((
                        true,
                        (
                            changeset,
                            LiveAcceptOutcome::Swapped {
                                frame_seq: rev.seq,
                                preserved_fields: Vec::new(),
                                observation: forge_runtime::live::LiveObservation {
                                    session_id: 0,
                                    revision_seq: rev.seq,
                                    frame_seq: 1,
                                    texts: Vec::new(),
                                    states: Default::default(),
                                    start_count: 0,
                                    handler_counts: Default::default(),
                                },
                            },
                        ),
                    ))
                }
            })
            .map_err(map_agent_err);
        self.live_edit = live_edit;
        match res {
            Ok((changeset, outcome)) => {
                match &outcome {
                    LiveAcceptOutcome::Swapped { .. } => {
                        self.pending_reset = None;
                        self.restart_live_session_public()?;
                    }
                    LiveAcceptOutcome::NeedsResetConfirmation { reset_scope, .. } => {
                        self.pending_reset = Some(crate::session::PendingReset {
                            changeset,
                            reset_scope: reset_scope.clone(),
                        });
                    }
                }
                Ok(outcome)
            }
            Err(e) => Err(e),
        }
    }
}
