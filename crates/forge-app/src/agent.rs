use crate::mode::InteractionMode;
use crate::session::{ForgeAppError, ForgeAppSession};
use forge_agent::{
    AgentError, AgentOrchestrator, AgentPort, ClarificationAnswer, JobSubmission, TargetScope,
};
use forge_project::{ProjectRevision, PublishFault};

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
            .map_err(|e| {
                ForgeAppError::Runtime(forge_runtime::RuntimeError::Execution(e.to_string()))
            })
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
            .map_err(|e| {
                ForgeAppError::Runtime(forge_runtime::RuntimeError::Execution(e.to_string()))
            })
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
            .map_err(|e| match e {
                AgentError::Project(pe) => ForgeAppError::Project(pe),
                AgentError::Runtime(re) => ForgeAppError::Runtime(re),
                other => ForgeAppError::Runtime(forge_runtime::RuntimeError::Execution(
                    other.to_string(),
                )),
            })?;
        self.restart_live_session_public()?;
        Ok(rev)
    }
}
