//! AutoForge V2 context-aware agent proposals, policy validation,
//! real streaming provider, bounded repair, and observed apply runner.

pub mod policy;
pub mod protocol;
pub mod provider;
pub mod runner;
pub mod secret;

pub use policy::{validate_proposal, ProposalPolicy, MAX_PATCH_BYTES, MAX_PROPOSAL_FILES};
pub use protocol::{
    AgentError, ClarificationAnswer, ClarificationQuestion, ContentBlockDelta, ContextSnapshot,
    JobRecord, JobState, Proposal, ProposalAssetDecl, ProposalFilePatch, StreamEvent, TargetScope,
    ToolRecord,
};
pub use provider::{
    AgentPort, CancelToken, ProviderConfig, ProviderReply, RealHttpProvider, ReplayProvider,
    ReplayStep,
};
pub use runner::{
    context_paths, AgentOrchestrator, AsyncJobPreparation, CandidateOutcome, JobSubmission,
};
pub use secret::{redact_secrets, SecretString};
