//! Authoring UI state models, proposal diff builder, and `CreationSlot` discovery
//! for `StudioOverlayUi` (Editable Inspector, Bottom AI Prompt/Diff Bar, Scope Modal).

use forge_agent::ProposalFilePatch;
use forge_app::{
    resolve_slot_binding, CreationSlot, ForgeAppSession, ProjectMemoryStore, ScopePreview,
    ScopeTier, SlotBindingState, SlotQuestion,
};
use forge_project::{FileEditKind, ForgeProject, SourceEntryKind, SourceKey};

/// Editable inspector field row synced from `InspectorState` with live draft text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectorFieldEntry {
    pub key: SourceKey,
    pub label: String,
    pub value_text: String,
    pub draft: String,
    pub editable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalDiffLine {
    pub prefix: char,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalFileDiff {
    pub rel_path: String,
    pub lines: Vec<ProposalDiffLine>,
}

/// Staged AI proposal ready for human review (`Accept` or `Reject`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingAiProposal {
    pub job_id: String,
    pub prompt: String,
    pub explanation: String,
    pub affected_files: Vec<String>,
    pub diffs: Vec<ProposalFileDiff>,
}

/// Three-tier scope confirmation modal awaiting explicit human approval or fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingScopeModal {
    pub prompt: String,
    pub preview: ScopePreview,
    pub single_fallback_key: Option<SourceKey>,
}

/// Progressive `CreationSlot` guidance card surfaced inside the authoring inspector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreationSlotCard {
    pub slot: CreationSlot,
    pub bound: bool,
    pub question: Option<SlotQuestion>,
    pub pending_job_id: Option<String>,
    pub draft_answer: String,
    pub status: String,
}

/// All authoring UI state hosted by `StudioRuntime` and rendered by `StudioOverlayUi`.
#[derive(Clone, Debug)]
pub struct AuthoringUiState {
    pub fields: Vec<InspectorFieldEntry>,
    pub ai_prompt: String,
    pub ai_scope_tier: ScopeTier,
    pub ai_status: String,
    pub ai_in_flight: bool,
    pub ai_stage: String,
    pub ai_stream_chars: usize,
    pub ai_stream_preview: String,
    pub active_job_id: Option<String>,
    pub pending_proposal: Option<PendingAiProposal>,
    pub scope_modal: Option<PendingScopeModal>,
    pub slots: Vec<CreationSlotCard>,
    pub preferences: Vec<String>,
}

impl Default for AuthoringUiState {
    fn default() -> Self {
        Self {
            fields: Vec::new(),
            ai_prompt: String::new(),
            ai_scope_tier: ScopeTier::SingleInstance,
            ai_status: String::new(),
            ai_in_flight: false,
            ai_stage: String::new(),
            ai_stream_chars: 0,
            ai_stream_preview: String::new(),
            active_job_id: None,
            pending_proposal: None,
            scope_modal: None,
            slots: Vec::new(),
            preferences: Vec::new(),
        }
    }
}

impl AuthoringUiState {
    /// Synchronize inspector drafts cleanly from `session`, preserving active drafts for unchanged keys.
    pub fn sync_from_session(
        &mut self,
        session: &ForgeAppSession,
        memory: Option<&ProjectMemoryStore>,
    ) {
        self.sync_current_fields(session, memory);
        let discovered = discover_project_slots(&session.project);
        let prev_cards = std::mem::take(&mut self.slots);
        self.slots = discovered
            .into_iter()
            .map(|slot| {
                let bound = matches!(
                    resolve_slot_binding(&session.project, &slot),
                    SlotBindingState::Bound { .. }
                );
                let prev = prev_cards.iter().find(|c| {
                    c.slot.owner_key.canonical() == slot.owner_key.canonical()
                        && c.slot.action == slot.action
                });
                CreationSlotCard {
                    slot,
                    bound,
                    question: prev.and_then(|c| c.question.clone()),
                    pending_job_id: prev.and_then(|c| c.pending_job_id.clone()),
                    draft_answer: prev.map(|c| c.draft_answer.clone()).unwrap_or_default(),
                    status: prev
                        .map(|c| c.status.clone())
                        .unwrap_or_else(|| if bound { "Bound" } else { "Unbound" }.to_string()),
                }
            })
            .collect();
    }

    /// Selection and preferences can change without a new project revision.
    pub(crate) fn sync_current_fields(
        &mut self,
        session: &ForgeAppSession,
        memory: Option<&ProjectMemoryStore>,
    ) {
        let prev_drafts: Vec<(SourceKey, String)> = self
            .fields
            .iter()
            .map(|f| (f.key.clone(), f.draft.clone()))
            .collect();

        self.fields = session
            .inspector
            .as_ref()
            .map(|ins| {
                ins.properties
                    .iter()
                    .map(|p| {
                        let existing_draft = prev_drafts
                            .iter()
                            .find(|(k, _)| k == &p.key)
                            .map(|(_, d)| d.clone());
                        InspectorFieldEntry {
                            key: p.key.clone(),
                            label: p.label.clone(),
                            value_text: p.value_text.clone(),
                            draft: existing_draft.unwrap_or_else(|| p.value_text.clone()),
                            editable: p.editable,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        if let Some(mem) = memory {
            self.preferences = mem.list().iter().map(|p| p.text.clone()).collect();
        }
    }

    pub fn force_refresh_inspector_drafts(&mut self, session: &ForgeAppSession) {
        self.fields = session
            .inspector
            .as_ref()
            .map(|ins| {
                ins.properties
                    .iter()
                    .map(|p| InspectorFieldEntry {
                        key: p.key.clone(),
                        label: p.label.clone(),
                        value_text: p.value_text.clone(),
                        draft: p.value_text.clone(),
                        editable: p.editable,
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
}

/// Build compact line-by-line diffs comparing current project files with staged AI file patches.
pub fn build_proposal_diffs(
    project: &ForgeProject,
    patches: &[ProposalFilePatch],
) -> Vec<ProposalFileDiff> {
    patches
        .iter()
        .map(|patch| {
            let asset_text = project
                .asset_files
                .get(&patch.rel_path)
                .and_then(|bytes| std::str::from_utf8(bytes).ok());
            let old_text = project
                .source_files
                .get(&patch.rel_path)
                .map(String::as_str)
                .or(asset_text)
                .unwrap_or("");
            let mut lines = Vec::new();
            match patch.kind {
                FileEditKind::Create | FileEditKind::Modify => {
                    let old_lines: Vec<&str> = old_text.lines().collect();
                    let new_lines: Vec<&str> = patch.new_content.lines().collect();
                    let max_len = old_lines.len().max(new_lines.len());
                    for idx in 0..max_len {
                        match (old_lines.get(idx), new_lines.get(idx)) {
                            (Some(o), Some(n)) if o == n => {}
                            (Some(o), Some(n)) => {
                                lines.push(ProposalDiffLine {
                                    prefix: '-',
                                    text: (*o).to_string(),
                                });
                                lines.push(ProposalDiffLine {
                                    prefix: '+',
                                    text: (*n).to_string(),
                                });
                            }
                            (Some(o), None) => lines.push(ProposalDiffLine {
                                prefix: '-',
                                text: (*o).to_string(),
                            }),
                            (None, Some(n)) => lines.push(ProposalDiffLine {
                                prefix: '+',
                                text: (*n).to_string(),
                            }),
                            (None, None) => {}
                        }
                        if lines.len() >= 12 {
                            break;
                        }
                    }
                    if lines.is_empty() && !new_lines.is_empty() {
                        lines.push(ProposalDiffLine {
                            prefix: '=',
                            text: "(no text delta)".to_string(),
                        });
                    }
                }
            }
            ProposalFileDiff {
                rel_path: patch.rel_path.clone(),
                lines,
            }
        })
        .collect()
}

/// Discover interactive `CreationSlot` hooks present in a project's sources/handlers.
pub fn discover_project_slots(project: &ForgeProject) -> Vec<CreationSlot> {
    let mut slots = Vec::new();
    let pid = project.revision.project_id.clone();
    let seq = project.revision.seq;

    for entry in &project.source_index.entries {
        if let SourceEntryKind::Handler { msg } = &entry.kind {
            if msg == "EnterGame" || msg == "FilterByFavorites" {
                let target_kind = if msg == "EnterGame" {
                    "scene".to_string()
                } else {
                    "filter".to_string()
                };
                slots.push(CreationSlot {
                    project_id: pid.clone(),
                    revision_seq: seq,
                    owner_key: entry.key.clone(),
                    action: msg.clone(),
                    target_kind,
                });
            }
        }
    }

    if slots.is_empty() {
        for (rel, content) in &project.source_files {
            if content.contains(".EnterGame") || content.contains("var slot_bound bool") {
                slots.push(CreationSlot {
                    project_id: pid.clone(),
                    revision_seq: seq,
                    owner_key: SourceKey::new(
                        &pid,
                        rel.trim_end_matches(".at"),
                        "App",
                        vec![],
                        vec!["EnterGame".into()],
                    ),
                    action: "EnterGame".into(),
                    target_kind: "scene".into(),
                });
                break;
            }
        }
    }

    slots
}
