//! Authoring UI state models, proposal diff builder, and `CreationSlot` discovery
//! for `StudioOverlayUi` (Editable Inspector, Bottom AI Prompt/Diff Bar, Scope Modal).

use forge_agent::ProposalFilePatch;
use forge_app::{
    resolve_slot_binding, CreationSlot, ForgeAppSession, ProjectMemoryStore, ScopePreview,
    ScopeTier, SlotBindingState, SlotQuestion,
};
use forge_project::{Changeset, EditKind, ForgeProject, SourceEntryKind, SourceKey};

/// Editable inspector field row synced from `InspectorState` with live draft text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectorFieldEntry {
    pub key: SourceKey,
    pub label: String,
    pub value_text: String,
    pub draft: String,
    pub editable: bool,
    pub error: Option<String>,
}

/// Determine the edit from the source literal, never from the user's draft.
/// Tuple edits splice source fragments, so only finite decimal literals may
/// cross this boundary. A computed attribute stays visible but read-only.
impl InspectorFieldEntry {
    pub(crate) fn edit_kind(&self, project: &ForgeProject) -> Result<EditKind, &'static str> {
        let original = project
            .source_index
            .get(&self.key)
            .and_then(|entry| entry.value_span.as_ref())
            .and_then(|span| {
                project
                    .source_files
                    .get(&span.rel_path)?
                    .get(span.start..span.end)
            })
            .ok_or("This property has no editable source.")?
            .trim();
        let draft = self.draft.trim();
        if original.starts_with('"') && serde_json::from_str::<String>(original).is_ok() {
            return Ok(EditKind::SetLiteralString(self.draft.clone()));
        }
        if matches!(original, "true" | "false") {
            return draft
                .parse()
                .map(EditKind::SetLiteralBool)
                .map_err(|_| "Enter true or false.");
        }
        if decimal(original) {
            return decimal(draft)
                .then(|| EditKind::SetLiteralNumber(draft.into()))
                .ok_or("Enter a finite number.");
        }
        match (tuple(original).as_slice(), tuple(draft).as_slice()) {
            ([_, _], [x, y]) => Ok(EditKind::SetTuple2((*x).into(), (*y).into())),
            ([_, _, _], [x, y, z]) => {
                Ok(EditKind::SetTuple3((*x).into(), (*y).into(), (*z).into()))
            }
            ([_, _], _) => Err("Enter two numbers, such as (12.0, 24.0)."),
            ([_, _, _], _) => Err("Enter three numbers, such as (1.0, 2.0, 3.0)."),
            _ => Err("This property is not a literal."),
        }
    }
}

fn decimal(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'+'))
        && value.parse::<f32>().is_ok_and(f32::is_finite)
}

fn tuple(value: &str) -> Vec<&str> {
    let Some(body) = value.strip_prefix('(').and_then(|s| s.strip_suffix(')')) else {
        return Vec::new();
    };
    let values: Vec<_> = body.split(',').map(str::trim).collect();
    if values.iter().all(|v| decimal(v)) {
        values
    } else {
        Vec::new()
    }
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
        let previous = std::mem::take(&mut self.fields);
        self.force_refresh_inspector_drafts(session);
        for field in &mut self.fields {
            if let Some(prev) = previous
                .iter()
                .find(|f| f.key == field.key && f.value_text == field.value_text)
            {
                field.draft.clone_from(&prev.draft);
                field.error.clone_from(&prev.error);
            }
        }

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
                    .map(|p| {
                        let mut field = InspectorFieldEntry {
                            key: p.key.clone(),
                            label: p.label.clone(),
                            value_text: p.value_text.clone(),
                            draft: p.value_text.clone(),
                            editable: p.editable,
                            error: None,
                        };
                        field.editable =
                            field.editable && field.edit_kind(&session.project).is_ok();
                        field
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
        .map(|p| file_diff(project, &p.rel_path, p.new_content.as_bytes()))
        .collect()
}

/// Review exactly what the validator staged. JSON patches and explicit asset
/// declarations both end up in the asset list.
pub(crate) fn build_changeset_diffs(
    project: &ForgeProject,
    changeset: &Changeset,
) -> Vec<ProposalFileDiff> {
    let mut diffs: Vec<_> = changeset
        .edits
        .iter()
        .map(|e| file_diff(project, &e.rel_path, &e.new_bytes))
        .chain(
            changeset
                .assets
                .iter()
                .map(|a| file_diff(project, &a.rel_path, &a.new_bytes)),
        )
        .collect();
    // The compact AI bar shows only the first two diffs. Keep a replacement
    // of live data visible even alongside several source files.
    diffs.sort_by_key(|diff| diff.rel_path != forge_runtime::DEFAULT_APP_DATA_REL);
    diffs
}

fn file_diff(project: &ForgeProject, path: &str, bytes: &[u8]) -> ProposalFileDiff {
    let old = project
        .source_files
        .get(path)
        .map(|s| s.as_bytes())
        .or_else(|| project.asset_files.get(path).map(Vec::as_slice))
        .unwrap_or_default();
    let mut lines = Vec::new();
    if let (Ok(old_text), Ok(new_text)) = (std::str::from_utf8(old), std::str::from_utf8(bytes)) {
        let mut before = old_text.lines();
        let mut after = new_text.lines();
        while lines.len() < 12 {
            let pair = (before.next(), after.next());
            if pair == (None, None) {
                break;
            }
            if pair.0 == pair.1 {
                continue;
            }
            for (prefix, line) in [('-', pair.0), ('+', pair.1)] {
                if let Some(text) = line {
                    lines.push(ProposalDiffLine {
                        prefix,
                        text: text.into(),
                    });
                }
            }
        }
        if lines.is_empty() && !new_text.is_empty() {
            lines.push(ProposalDiffLine {
                prefix: '=',
                text: "(no text delta)".into(),
            });
        }
    } else {
        lines.push(ProposalDiffLine {
            prefix: '~',
            text: format!("Binary asset ({} bytes → {} bytes)", old.len(), bytes.len()),
        });
    }
    ProposalFileDiff {
        rel_path: path.into(),
        lines,
    }
}

/// Discover interactive `CreationSlot` hooks present in a project's sources/handlers.
pub fn discover_project_slots(project: &ForgeProject) -> Vec<CreationSlot> {
    let mut slots = Vec::new();
    let pid = project.revision.project_id.clone();
    let seq = project.revision.seq;

    for entry in &project.source_index.entries {
        if let SourceEntryKind::Handler { msg } = &entry.kind {
            if matches!(
                msg.as_str(),
                "EnterGame" | "FilterByFavorites" | "FilterFavorites"
            ) {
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
