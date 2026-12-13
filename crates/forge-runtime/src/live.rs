//! PLAN-008: Live editing compatibility classification, isolated candidate preview,
//! frame-boundary state preservation (`ComponentEventSessionProgram::open_session`),
//! explicit reset gating for incompatible edits, transactional fallback, and
//! generational asset replacement with last-owner release.

use crate::language::LanguagePort;
use crate::preview::{OwnerRegistry, PreviewGrants, PreviewRequest, PreviewSession, RuntimeError};
use crate::selection::ViewportTransform;
use ace_av::age_component::ComponentFieldValue;
use ace_av::component_event_sessions::{ComponentEventSession, ComponentEventSessionProgram};
use ace_core::source::age_h0::LegacyWidgetAlias;
use forge_project::{Changeset, ForgeProject, ProjectError, ProjectRevision, PublishFault};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

static NEXT_LIVE_SESSION_ID: AtomicU64 = AtomicU64::new(10_000);

/// Explicit allowlist of live state fields permitted to migrate across compatible edits.
/// File handles, GPU handles, external side-effect counters, and execution stacks are
/// never added to this allowlist and never copied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreservationAllowlist {
    pub allowed_fields: BTreeSet<String>,
}

impl PreservationAllowlist {
    pub fn new<I, S>(fields: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            allowed_fields: fields.into_iter().map(Into::into).collect(),
        }
    }

    pub fn default_app_and_game() -> Self {
        Self::new([
            "input_text",
            "player_x",
            "player_y",
            "quest_stage",
            "quest_accepted",
            "camera_angle",
            "started",
        ])
    }

    pub fn contains(&self, field: &str) -> bool {
        self.allowed_fields.contains(field)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldTypeChange {
    pub field: String,
    pub old_type: String,
    pub new_type: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompatibilityDecision {
    Compatible {
        preserved_fields: Vec<String>,
    },
    Incompatible {
        changed_fields: Vec<FieldTypeChange>,
        removed_fields: Vec<String>,
        reset_scope: Vec<String>,
    },
}

/// Compares declared model schemas between the running revision and the candidate revision.
/// Only explicitly allowlisted fields whose names & types remain identical may migrate live;
/// type changes or removed allowlisted fields force explicit reset confirmation (`Stop/Run`).
pub fn classify_live_compatibility(
    old_fields: &[(String, String)],
    new_fields: &[(String, String)],
    allowlist: &PreservationAllowlist,
) -> CompatibilityDecision {
    let old_map: BTreeMap<&str, &str> = old_fields
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();
    let new_map: BTreeMap<&str, &str> = new_fields
        .iter()
        .map(|(n, t)| (n.as_str(), t.as_str()))
        .collect();

    let mut changed_fields = Vec::new();
    let mut removed_fields = Vec::new();
    let mut preserved_fields = Vec::new();

    for (name, old_ty) in &old_map {
        match new_map.get(name) {
            None => {
                if allowlist.contains(name) {
                    removed_fields.push((*name).to_string());
                }
            }
            Some(new_ty) if new_ty != old_ty => {
                changed_fields.push(FieldTypeChange {
                    field: (*name).to_string(),
                    old_type: (*old_ty).to_string(),
                    new_type: (*new_ty).to_string(),
                });
            }
            Some(_) => {
                if allowlist.contains(name) {
                    preserved_fields.push((*name).to_string());
                }
            }
        }
    }

    if changed_fields.is_empty() && removed_fields.is_empty() {
        CompatibilityDecision::Compatible { preserved_fields }
    } else {
        let mut reset_scope: Vec<String> = changed_fields
            .iter()
            .map(|c| format!("{}: {} -> {}", c.field, c.old_type, c.new_type))
            .collect();
        for rem in &removed_fields {
            reset_scope.push(format!("{rem}: removed"));
        }
        CompatibilityDecision::Incompatible {
            changed_fields,
            removed_fields,
            reset_scope,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveObservation {
    pub session_id: u64,
    pub revision_seq: u64,
    pub frame_seq: u64,
    pub texts: Vec<String>,
    pub states: BTreeMap<String, ComponentFieldValue>,
    pub start_count: u64,
    pub handler_counts: BTreeMap<String, u64>,
}

pub struct LiveCandidatePreview {
    pub candidate_files: BTreeMap<String, String>,
    pub compatibility: CompatibilityDecision,
    pub candidate_program: ComponentEventSessionProgram,
    pub entry_rel_path: String,
    pub preview_texts: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum LiveAcceptOutcome {
    Swapped {
        frame_seq: u64,
        preserved_fields: Vec<String>,
        observation: LiveObservation,
    },
    NeedsResetConfirmation {
        changed_fields: Vec<FieldTypeChange>,
        removed_fields: Vec<String>,
        reset_scope: Vec<String>,
    },
}

#[derive(Debug, Error)]
pub enum LiveError {
    #[error("live session is closed")]
    SessionClosed,

    #[error("live session preparation fault: {0}")]
    PrepareFailed(String),

    #[error("no pending candidate preview to accept")]
    NoPendingPreview,

    #[error("stale revision during live commit: expected {expected}, live {actual}")]
    StaleRevision { expected: u64, actual: u64 },

    #[error("live commit refused: schema incompatible ({0})")]
    IncompatibleNeedsReset(String),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),

    #[error(transparent)]
    Project(#[from] ProjectError),
}

pub struct LiveEditSession {
    pub session_id: u64,
    pub project_id: String,
    pub revision_seq: u64,
    pub frame_seq: u64,
    pub start_count: u64,
    pub handler_counts: BTreeMap<String, u64>,
    pub allowlist: PreservationAllowlist,
    entry_rel_path: String,
    program: ComponentEventSessionProgram,
    session: ComponentEventSession,
    pending: Option<LiveCandidatePreview>,
    registry: OwnerRegistry,
    closed: bool,
}

impl Drop for LiveEditSession {
    fn drop(&mut self) {
        if !self.closed {
            self.closed = true;
            self.session.close();
            self.registry.unregister_external_session(self.session_id);
        }
    }
}

impl LiveEditSession {
    /// Opens a live AV session from `project`, registering ownership with `registry` and
    /// optionally running `"Start"` once on cold boot.
    pub fn open(
        project: &ForgeProject,
        allowlist: PreservationAllowlist,
        registry: OwnerRegistry,
        dispatch_start: bool,
    ) -> Result<Self, LiveError> {
        let (entry_rel_path, source) = find_entry_at(&project.source_files)?;
        let program = ComponentEventSessionProgram::compile(
            &source,
            &entry_rel_path,
            LegacyWidgetAlias::Accept,
        )
        .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;
        let mut session = program
            .open_session(&[])
            .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;

        let mut handler_counts = BTreeMap::new();
        let mut start_count = 0_u64;
        if dispatch_start && program.handlers().iter().any(|h| h.msg == "Start") {
            let _ = session
                .dispatch("Start", &[])
                .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;
            start_count = 1;
            handler_counts.insert("Start".to_string(), 1);
        }

        let session_id = NEXT_LIVE_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        registry.register_external_session(session_id);

        Ok(Self {
            session_id,
            project_id: project.revision.project_id.clone(),
            revision_seq: project.revision.seq,
            frame_seq: 1,
            start_count,
            handler_counts,
            allowlist,
            entry_rel_path,
            program,
            session,
            pending: None,
            registry,
            closed: false,
        })
    }

    pub fn close(mut self) {
        if !self.closed {
            self.closed = true;
            self.pending = None;
            self.session.close();
            self.registry.unregister_external_session(self.session_id);
        }
    }

    pub fn observe(&mut self) -> Result<LiveObservation, LiveError> {
        if self.closed {
            return Err(LiveError::SessionClosed);
        }
        let texts = self
            .session
            .read_texts()
            .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;
        let raw_states = self
            .session
            .read_states()
            .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;
        let states: BTreeMap<String, ComponentFieldValue> = raw_states.into_iter().collect();
        Ok(LiveObservation {
            session_id: self.session_id,
            revision_seq: self.revision_seq,
            frame_seq: self.frame_seq,
            texts,
            states,
            start_count: self.start_count,
            handler_counts: self.handler_counts.clone(),
        })
    }

    pub fn dispatch_live(
        &mut self,
        msg: &str,
        args: &[ComponentFieldValue],
    ) -> Result<LiveObservation, LiveError> {
        if self.closed {
            return Err(LiveError::SessionClosed);
        }
        let _ = self
            .session
            .dispatch(msg, args)
            .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;
        if msg == "Start" {
            self.start_count += 1;
        }
        *self.handler_counts.entry(msg.to_string()).or_insert(0) += 1;
        self.frame_seq += 1;
        self.observe()
    }

    /// Compiles and previews candidate changes strictly in isolation without touching
    /// or interrupting the live running session.
    pub fn begin_candidate_preview(
        &mut self,
        candidate_files: &BTreeMap<String, String>,
        candidate_assets: &BTreeMap<String, Vec<u8>>,
        simulate_prepare_fail: bool,
    ) -> Result<CompatibilityDecision, LiveError> {
        if self.closed {
            return Err(LiveError::SessionClosed);
        }
        if simulate_prepare_fail {
            return Err(LiveError::PrepareFailed(
                "injected candidate preparation failure".into(),
            ));
        }

        LanguagePort::verify_project(candidate_files).map_err(|diags| {
            LiveError::PrepareFailed(
                diags
                    .into_iter()
                    .map(|d| format!("{}: {}", d.code, d.message))
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        })?;

        let (entry_rel_path, src) = find_entry_at(candidate_files)?;
        let candidate_program =
            ComponentEventSessionProgram::compile(&src, &entry_rel_path, LegacyWidgetAlias::Accept)
                .map_err(LiveError::PrepareFailed)?;

        // Run an isolated PreviewSession verification pass and close it cleanly.
        let mut isolated = PreviewSession::start(
            PreviewRequest {
                project_id: self.project_id.clone(),
                revision_seq: self.revision_seq + 1,
                candidate_files: candidate_files.clone(),
                candidate_assets: candidate_assets.clone(),
                grants: PreviewGrants::default_minimal(),
                viewport: ViewportTransform::default(),
            },
            Some(self.registry.clone()),
        )?;
        let obs = isolated.observe()?;
        isolated.close();

        let compatibility = classify_live_compatibility(
            self.program.fields(),
            candidate_program.fields(),
            &self.allowlist,
        );

        self.pending = Some(LiveCandidatePreview {
            candidate_files: candidate_files.clone(),
            compatibility: compatibility.clone(),
            candidate_program,
            entry_rel_path,
            preview_texts: obs.texts,
        });

        Ok(compatibility)
    }

    pub fn cancel_pending_preview(&mut self) {
        self.pending = None;
    }

    /// Accepts the staged candidate at a controlled frame boundary:
    /// - Re-checks accepted revision;
    /// - For incompatible schema edits, returns `NeedsResetConfirmation` keeping old session intact;
    /// - For compatible edits, captures latest allowlisted live state right before swap, seeds
    ///   new session natively (`open_session`), persists via `ForgeProject::apply_changeset` first,
    ///   and only then swaps live session without re-entering `Start` or duplicating prior handlers.
    pub fn accept_preview_at_frame_boundary(
        &mut self,
        project: &mut ForgeProject,
        changeset: &Changeset,
        fault: Option<PublishFault>,
    ) -> Result<LiveAcceptOutcome, LiveError> {
        if self.closed {
            return Err(LiveError::SessionClosed);
        }
        if project.revision.seq != self.revision_seq {
            return Err(LiveError::StaleRevision {
                expected: self.revision_seq,
                actual: project.revision.seq,
            });
        }
        let Some(pending) = self.pending.take() else {
            return Err(LiveError::NoPendingPreview);
        };

        match pending.compatibility {
            CompatibilityDecision::Incompatible {
                changed_fields,
                removed_fields,
                reset_scope,
            } => Ok(LiveAcceptOutcome::NeedsResetConfirmation {
                changed_fields,
                removed_fields,
                reset_scope,
            }),
            CompatibilityDecision::Compatible { preserved_fields } => {
                // Capture the LATEST live allowlisted state right at the safe frame boundary.
                let live_states = self
                    .session
                    .read_states()
                    .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;
                let mut initials: Vec<(String, ComponentFieldValue)> = Vec::new();
                for (name, val) in live_states {
                    if self.allowlist.contains(&name) && preserved_fields.iter().any(|p| p == &name)
                    {
                        initials.push((name, val));
                    }
                }

                // Prepare seeded candidate session BEFORE writing/committing disk revision.
                let mut new_session = pending
                    .candidate_program
                    .open_session(&initials)
                    .map_err(LiveError::PrepareFailed)?;

                // Persist to project journal before swapping live state; on fault, discard
                // candidate session cleanly and preserve the running live session!
                let rev: ProjectRevision = match project.apply_changeset(changeset, fault) {
                    Ok(r) => r,
                    Err(e) => {
                        new_session.close();
                        return Err(LiveError::Project(e));
                    }
                };

                self.session.close();
                self.session = new_session;
                self.program = pending.candidate_program;
                self.entry_rel_path = pending.entry_rel_path;
                self.revision_seq = rev.seq;
                self.frame_seq += 1;

                let obs = self.observe()?;
                Ok(LiveAcceptOutcome::Swapped {
                    frame_seq: self.frame_seq,
                    preserved_fields,
                    observation: obs,
                })
            }
        }
    }

    /// Explicit Stop/Run reset after user confirms incompatible schema change.
    pub fn confirm_explicit_reset(
        &mut self,
        project: &mut ForgeProject,
        changeset: &Changeset,
        fault: Option<PublishFault>,
        dispatch_start: bool,
    ) -> Result<LiveObservation, LiveError> {
        if self.closed {
            return Err(LiveError::SessionClosed);
        }
        self.pending = None;
        let rev = project.apply_changeset(changeset, fault)?;
        let (entry_rel_path, source) = find_entry_at(&project.source_files)?;
        let program = ComponentEventSessionProgram::compile(
            &source,
            &entry_rel_path,
            LegacyWidgetAlias::Accept,
        )
        .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;
        let mut session = program
            .open_session(&[])
            .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;

        if dispatch_start && program.handlers().iter().any(|h| h.msg == "Start") {
            let _ = session
                .dispatch("Start", &[])
                .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;
            self.start_count += 1;
            *self.handler_counts.entry("Start".into()).or_insert(0) += 1;
        }

        self.session.close();
        self.session = session;
        self.program = program;
        self.entry_rel_path = entry_rel_path;
        self.revision_seq = rev.seq;
        self.frame_seq += 1;
        self.observe()
    }

    /// Reverts the last source edit via `ForgeProject::undo` while preserving compatible
    /// live user state (e.g. reverting color never deletes typed user input).
    pub fn undo_preserving_live_state(
        &mut self,
        project: &mut ForgeProject,
    ) -> Result<LiveObservation, LiveError> {
        self.apply_history_preserving_live_state(project, true)
    }

    /// Re-applies the last undone source edit via `ForgeProject::redo` while preserving compatible
    /// live user state.
    pub fn redo_preserving_live_state(
        &mut self,
        project: &mut ForgeProject,
    ) -> Result<LiveObservation, LiveError> {
        self.apply_history_preserving_live_state(project, false)
    }

    fn apply_history_preserving_live_state(
        &mut self,
        project: &mut ForgeProject,
        is_undo: bool,
    ) -> Result<LiveObservation, LiveError> {
        if self.closed {
            return Err(LiveError::SessionClosed);
        }
        let live_states = self
            .session
            .read_states()
            .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;

        let history_out = if is_undo {
            project.undo()?
        } else {
            project.redo()?
        };
        let (entry_rel_path, source) = find_entry_at(&project.source_files)?;
        let target_program = ComponentEventSessionProgram::compile(
            &source,
            &entry_rel_path,
            LegacyWidgetAlias::Accept,
        )
        .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?;

        let compat = classify_live_compatibility(
            self.program.fields(),
            target_program.fields(),
            &self.allowlist,
        );

        let new_session = match compat {
            CompatibilityDecision::Compatible { preserved_fields } => {
                let initials: Vec<(String, ComponentFieldValue)> = live_states
                    .into_iter()
                    .filter(|(n, _)| {
                        self.allowlist.contains(n) && preserved_fields.iter().any(|p| p == n)
                    })
                    .collect();
                target_program
                    .open_session(&initials)
                    .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?
            }
            CompatibilityDecision::Incompatible { .. } => target_program
                .open_session(&[])
                .map_err(|e| LiveError::Runtime(RuntimeError::Execution(e)))?,
        };

        self.session.close();
        self.session = new_session;
        self.program = target_program;
        self.entry_rel_path = entry_rel_path;
        self.revision_seq = history_out.revision.seq;
        self.frame_seq += 1;
        self.observe()
    }
}

fn find_entry_at(files: &BTreeMap<String, String>) -> Result<(String, String), LiveError> {
    files
        .iter()
        .find(|(p, _)| p.ends_with("app.at"))
        .or_else(|| files.iter().find(|(p, _)| p.ends_with(".at")))
        .map(|(p, s)| (p.clone(), s.clone()))
        .ok_or_else(|| LiveError::PrepareFailed("project contains no .at source file".into()))
}

// ============================================================================
// Generational Asset Replacement & Last-Owner Frame Fence Release (V-LIVE-RACE)
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedAssetGen {
    pub project_id: String,
    pub object_key: String,
    pub generation: u64,
    pub sha256: String,
    pub bytes: Vec<u8>,
    pub frame_refcount: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetFramePin {
    pub object_key: String,
    pub generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetCompletionOutcome {
    Activated {
        generation: u64,
        sha256: String,
        retired_count: usize,
    },
    DiscardedStale {
        stale_gen: u64,
        active_gen: u64,
    },
    RejectedCorruptKeepPrevious {
        attempted_gen: u64,
        kept_gen: Option<u64>,
        zero_black_frame: bool,
    },
    DiscardedClosed,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetManagerSnapshot {
    pub active_assets: usize,
    pub retired_assets: usize,
    pub pending_tasks: usize,
    pub closed: bool,
}

/// Manages background texture/asset replacements keyed by `(project_id, object_key, generation)`.
/// Enforces highest-generation monotonic switching, keeps prior generation alive until the
/// last in-flight CPU/GPU frame user releases its fence pin, and prevents corrupt assets from
/// causing black frames.
#[derive(Clone, Debug, Default)]
pub struct AssetGenerationManager {
    project_id: String,
    next_gen: BTreeMap<String, u64>,
    active: BTreeMap<String, LoadedAssetGen>,
    retired: Vec<LoadedAssetGen>,
    pending_tasks: BTreeSet<(String, u64)>,
    closed: bool,
}

impl AssetGenerationManager {
    pub fn new(project_id: impl Into<String>) -> Self {
        Self {
            project_id: project_id.into(),
            next_gen: BTreeMap::new(),
            active: BTreeMap::new(),
            retired: Vec::new(),
            pending_tasks: BTreeSet::new(),
            closed: false,
        }
    }

    pub fn request_replacement(&mut self, object_key: &str) -> u64 {
        let gen = {
            let entry = self.next_gen.entry(object_key.to_string()).or_insert(0);
            *entry += 1;
            *entry
        };
        if !self.closed {
            self.pending_tasks.insert((object_key.to_string(), gen));
        }
        gen
    }

    pub fn complete_replacement(
        &mut self,
        project_id: &str,
        object_key: &str,
        generation: u64,
        bytes: Vec<u8>,
    ) -> AssetCompletionOutcome {
        self.pending_tasks
            .remove(&(object_key.to_string(), generation));

        if self.closed || project_id != self.project_id {
            return AssetCompletionOutcome::DiscardedClosed;
        }

        let current_gen = self
            .active
            .get(object_key)
            .map(|a| a.generation)
            .unwrap_or(0);
        if generation <= current_gen {
            return AssetCompletionOutcome::DiscardedStale {
                stale_gen: generation,
                active_gen: current_gen,
            };
        }

        if !is_valid_texture_payload(&bytes) {
            return AssetCompletionOutcome::RejectedCorruptKeepPrevious {
                attempted_gen: generation,
                kept_gen: if current_gen > 0 {
                    Some(current_gen)
                } else {
                    None
                },
                zero_black_frame: true,
            };
        }

        let mut h = Sha256::new();
        h.update(&bytes);
        let sha256 = format!("{:x}", h.finalize());

        if let Some(prev) = self.active.remove(object_key) {
            if prev.frame_refcount > 0 {
                self.retired.push(prev);
            }
        }

        self.active.insert(
            object_key.to_string(),
            LoadedAssetGen {
                project_id: project_id.to_string(),
                object_key: object_key.to_string(),
                generation,
                sha256: sha256.clone(),
                bytes,
                frame_refcount: 0,
            },
        );

        AssetCompletionOutcome::Activated {
            generation,
            sha256,
            retired_count: self.retired.len(),
        }
    }

    pub fn acquire_frame_pin(&mut self, object_key: &str) -> Option<AssetFramePin> {
        let entry = self.active.get_mut(object_key)?;
        entry.frame_refcount += 1;
        Some(AssetFramePin {
            object_key: entry.object_key.clone(),
            generation: entry.generation,
        })
    }

    pub fn release_frame_pin(&mut self, pin: AssetFramePin) {
        if let Some(entry) = self.active.get_mut(&pin.object_key) {
            if entry.generation == pin.generation && entry.frame_refcount > 0 {
                entry.frame_refcount -= 1;
            }
        }
        for ret in &mut self.retired {
            if ret.object_key == pin.object_key
                && ret.generation == pin.generation
                && ret.frame_refcount > 0
            {
                ret.frame_refcount -= 1;
            }
        }
        self.retired.retain(|r| r.frame_refcount > 0);
    }

    pub fn active_generation(&self, object_key: &str) -> Option<&LoadedAssetGen> {
        self.active.get(object_key)
    }

    pub fn retired_generations(&self) -> &[LoadedAssetGen] {
        &self.retired
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.active.clear();
        self.retired.clear();
        self.pending_tasks.clear();
    }

    pub fn snapshot(&self) -> AssetManagerSnapshot {
        AssetManagerSnapshot {
            active_assets: self.active.len(),
            retired_assets: self.retired.len(),
            pending_tasks: self.pending_tasks.len(),
            closed: self.closed,
        }
    }
}

fn is_valid_texture_payload(bytes: &[u8]) -> bool {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    bytes.len() >= 16 && bytes.starts_with(PNG_SIG)
}
