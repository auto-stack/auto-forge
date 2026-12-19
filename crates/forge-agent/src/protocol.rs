use forge_project::{FileEditKind, ProjectError, ProjectRevision, SourceKey};
use forge_runtime::{RuntimeError, Selection, SourceDiagnostic};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlockDelta {
    TextDelta { text: String },
    InputJsonDelta { partial_json: String },
    ThinkingDelta { thinking: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    MessageStart {
        id: String,
        model: String,
    },
    ContentBlockDelta {
        index: u32,
        delta: ContentBlockDelta,
    },
    MessageDelta {
        stop_reason: Option<String>,
    },
    MessageStop,
    Error {
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetScope {
    SingleInstance {
        key: SourceKey,
    },
    ExplicitCollection {
        keys: Vec<SourceKey>,
        confirmed: bool,
    },
    GeneratorRule {
        rule_key: SourceKey,
        affected_summary: String,
        confirmed: bool,
    },
    ProjectWide {
        confirmed: bool,
    },
    EmptyBaseline {
        project_kind: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextSnapshot {
    pub project_id: String,
    pub base_revision: ProjectRevision,
    pub request_id: String,
    pub page_or_scene: String,
    pub selection: Option<Selection>,
    pub scope: TargetScope,
    /// Only explicitly authorized project source files (never `.forge/`, never secrets).
    pub authorized_files: BTreeMap<String, String>,
    pub diagnostics: Vec<SourceDiagnostic>,
    /// Confirmed user preferences from Plan 006 project memory (empty in Plan 002).
    pub confirmed_preferences: Vec<String>,
    pub context_hash: String,
}

impl ContextSnapshot {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        project_id: impl Into<String>,
        base_revision: ProjectRevision,
        request_id: impl Into<String>,
        page_or_scene: impl Into<String>,
        selection: Option<Selection>,
        scope: TargetScope,
        raw_files: &BTreeMap<String, String>,
        diagnostics: Vec<SourceDiagnostic>,
        confirmed_preferences: Vec<String>,
    ) -> Self {
        let project_id = project_id.into();
        let request_id = request_id.into();
        let page_or_scene = page_or_scene.into();
        // A template can carry initial data. A live app's tasks and form values are private.
        let authorized_files: BTreeMap<String, String> = raw_files
            .iter()
            .filter(|(path, _)| {
                !path.split(['/', '\\']).any(|part| part.starts_with('.'))
                    && (matches!(scope, TargetScope::EmptyBaseline { .. })
                        || !path.eq_ignore_ascii_case("app_data.json"))
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        let mut hasher = Sha256::new();
        hasher.update(request_id.as_bytes());
        hasher.update(b"\0");
        hasher.update(project_id.as_bytes());
        hasher.update(b":");
        hasher.update(base_revision.seq.to_string().as_bytes());
        hasher.update(b":");
        hasher.update(base_revision.content_digest().as_bytes());
        hasher.update(b":");
        hasher.update(page_or_scene.as_bytes());
        if let Ok(scope_json) = serde_json::to_vec(&scope) {
            hasher.update(b":S:");
            hasher.update(&scope_json);
        }
        if let Ok(sel_json) = serde_json::to_vec(&selection) {
            hasher.update(b":SEL:");
            hasher.update(&sel_json);
        }
        for (path, content) in &authorized_files {
            hasher.update(b"\nFILE:");
            hasher.update(path.as_bytes());
            hasher.update(b"\n");
            hasher.update(content.as_bytes());
        }
        for diag in &diagnostics {
            hasher.update(b"\nDIAG:");
            hasher.update(diag.rel_path.as_bytes());
            hasher.update(b":");
            hasher.update(diag.message.as_bytes());
        }
        for pref in &confirmed_preferences {
            hasher.update(b"\nPREF:");
            hasher.update(pref.as_bytes());
        }
        let digest = hasher.finalize();
        let mut context_hash = String::with_capacity(digest.len() * 2);
        for b in digest {
            use std::fmt::Write;
            let _ = write!(&mut context_hash, "{b:02x}");
        }

        Self {
            project_id,
            base_revision,
            request_id,
            page_or_scene,
            selection,
            scope,
            authorized_files,
            diagnostics,
            confirmed_preferences,
            context_hash,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClarificationQuestion {
    pub question_id: String,
    pub prompt: String,
    pub options: Vec<String>,
    pub affected_keys: Vec<SourceKey>,
    pub base_revision: ProjectRevision,
    pub context_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClarificationAnswer {
    pub question_id: String,
    pub project_id: String,
    pub base_revision: ProjectRevision,
    pub response_text: String,
    pub confirmed_keys: Vec<SourceKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalFilePatch {
    pub rel_path: String,
    pub kind: FileEditKind,
    pub new_content: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposalAssetDecl {
    pub rel_path: String,
    pub bytes: Vec<u8>,
    pub license: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proposal {
    pub job_id: String,
    pub base_revision: ProjectRevision,
    pub context_hash: String,
    pub scope: TargetScope,
    pub edits: Vec<ProposalFilePatch>,
    pub assets: Vec<ProposalAssetDecl>,
    pub explanation: String,
    #[serde(default)]
    pub requested_tools: Vec<String>,
    #[serde(default)]
    pub requested_grants: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum JobState {
    Queued,
    Planning,
    NeedsClarification(ClarificationQuestion),
    Proposed,
    Validating,
    PreviewReady,
    Applied,
    Rejected,
    Cancelled,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRecord {
    pub tool_name: String,
    pub ok: bool,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobRecord {
    pub job_id: String,
    pub project_id: String,
    pub prompt: String,
    pub base_revision: ProjectRevision,
    pub context_hash: String,
    pub state: JobState,
    pub proposal: Option<Proposal>,
    pub tool_records: Vec<ToolRecord>,
    pub diagnostics: Vec<SourceDiagnostic>,
    pub repair_attempts: u32,
    pub max_repair_attempts: u32,
    #[serde(default)]
    pub pending_scope: Option<TargetScope>,
}

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("provider not configured (missing API key / profile): {0}")]
    ProviderNotConfigured(String),

    #[error("provider transport/API error: {0}")]
    ProviderError(String),

    #[error("stale context: expected revision seq {expected_seq} / hash {expected_hash}, current seq {actual_seq} / hash {actual_hash}")]
    StaleContext {
        expected_seq: u64,
        actual_seq: u64,
        expected_hash: String,
        actual_hash: String,
    },

    #[error("policy budget exceeded ({kind}): limit {limit}, actual {actual}")]
    PolicyBudgetExceeded {
        kind: String,
        limit: usize,
        actual: usize,
    },

    #[error("unauthorized tool `{0}` requested by model")]
    UnauthorizedTool(String),

    #[error("unauthorized grant `{0}` requested by model")]
    UnauthorizedGrant(String),

    #[error("scope violation: {0}")]
    ScopeViolation(String),

    #[error("clarification required before proceeding: {0}")]
    ClarificationRequired(String),

    #[error("clarification answer is stale or belongs to another project")]
    StaleClarification,

    #[error("job `{0}` cancelled")]
    Cancelled(String),

    #[error("job `{0}` is already Applied and cannot be cancelled")]
    AlreadyApplied(String),

    #[error("job `{0}` not found")]
    JobNotFound(String),

    #[error("compile/verify failed after {attempts} repair attempt(s)")]
    CompileFailed {
        attempts: u32,
        diagnostics: Vec<SourceDiagnostic>,
    },

    #[error(transparent)]
    Project(#[from] ProjectError),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serde(#[from] serde_json::Error),
}
