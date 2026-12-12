use crate::mode::{AppDispatcher, DispatchAction, InteractionMode};
use ace_av::age_component::ComponentFieldValue;
use forge_project::{
    Changeset, EditIntent, ForgeProject, ProjectError, ProjectRevision, PublishFault,
    SourceEntryKind, SourceKey, UndoOutcome,
};
use forge_runtime::preview::OwnerRegistry;
use forge_runtime::selection::validate_selection;
use forge_runtime::{
    HitElement, Observation, PreviewGrants, PreviewRequest, PreviewSession, RuntimeError,
    Selection, ViewportTransform,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorProperty {
    pub key: SourceKey,
    pub label: String,
    pub value_text: String,
    pub editable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorState {
    pub selection: Selection,
    pub hierarchy: Vec<String>,
    pub source_location: Option<String>,
    pub readonly_reason: Option<String>,
    pub properties: Vec<InspectorProperty>,
    /// Context-only prompt buffer in PLAN-001 (model calls belong to PLAN-002).
    pub prompt_buffer: String,
}

pub struct CandidatePreview {
    pub intent: EditIntent,
    pub changeset: Changeset,
    pub session: PreviewSession,
    pub initial_observation: Observation,
}

#[derive(Debug, Error)]
pub enum ForgeAppError {
    #[error(transparent)]
    Project(#[from] ProjectError),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),

    #[error("no candidate preview is currently active")]
    NoPendingCandidate,

    #[error("editor action rejected in Play mode")]
    DisallowedInPlayMode,
}

pub struct ForgeAppSession {
    pub project: ForgeProject,
    pub live: PreviewSession,
    pub candidate: Option<CandidatePreview>,
    pub dispatcher: AppDispatcher,
    pub selection: Option<Selection>,
    pub inspector: Option<InspectorState>,
    pub registry: OwnerRegistry,
    pub viewport: ViewportTransform,
    extra_elements: Vec<HitElement>,
}

impl ForgeAppSession {
    pub fn open(root: &Path) -> Result<Self, ForgeAppError> {
        let project = ForgeProject::open(root)?;
        let registry = OwnerRegistry::default();
        let viewport = ViewportTransform::default();
        let live = PreviewSession::start(
            PreviewRequest {
                project_id: project.revision.project_id.clone(),
                revision_seq: project.revision.seq,
                candidate_files: project.source_files.clone(),
                candidate_assets: project.asset_files.clone(),
                grants: PreviewGrants::default_minimal(),
                viewport,
            },
            Some(registry.clone()),
        )?;

        Ok(Self {
            project,
            live,
            candidate: None,
            dispatcher: AppDispatcher::new(),
            selection: None,
            inspector: None,
            registry,
            viewport,
            extra_elements: Vec::new(),
        })
    }

    pub fn set_mode(&mut self, mode: InteractionMode) {
        self.dispatcher.set_mode(mode);
        if mode == InteractionMode::Play {
            self.selection = None;
            self.inspector = None;
        }
    }

    pub fn register_extra_hit_element(&mut self, element: HitElement) {
        self.extra_elements.push(element);
    }

    pub fn hit_elements(&self) -> Vec<HitElement> {
        let mut all = self.live.hit_elements();
        all.extend(self.extra_elements.iter().cloned());
        all
    }

    pub fn click_at(
        &mut self,
        pointer_logical: [f32; 2],
        alt_key: bool,
    ) -> Result<DispatchAction, ForgeAppError> {
        let elements = self.hit_elements();
        let obs = self.live.observe()?;
        self.dispatcher
            .pointer_down(&self.viewport, pointer_logical, alt_key, &elements);
        let action = self.dispatcher.pointer_up(
            &self.project.revision.project_id,
            self.project.revision.seq,
            self.live.session_id,
            obs.frame_seq,
        );
        self.handle_dispatch_action(&action)?;
        Ok(action)
    }

    pub fn click_element_by_label(
        &mut self,
        label_or_instance: &str,
        alt_key: bool,
    ) -> Result<DispatchAction, ForgeAppError> {
        let elements = self.hit_elements();
        let target = elements
            .iter()
            .find(|e| e.instance_path.iter().any(|seg| seg == label_or_instance))
            .ok_or_else(|| {
                RuntimeError::InvalidSelection(format!("no visible element `{label_or_instance}`"))
            })?;
        let pt = match target.kind {
            forge_runtime::HitLayer::Ui | forge_runtime::HitLayer::SyntheticReadOnly => [
                target.bounds[0] + target.bounds[2] * 0.5,
                target.bounds[1] + target.bounds[3] * 0.5,
            ],
            forge_runtime::HitLayer::Scene2D => {
                let wx = target.bounds[0] + target.bounds[2] * 0.5;
                let wy = target.bounds[1] + target.bounds[3] * 0.5;
                let sx =
                    self.viewport.width * 0.5 + (wx - self.viewport.pan_x) * self.viewport.zoom;
                let sy =
                    self.viewport.height * 0.5 - (wy - self.viewport.pan_y) * self.viewport.zoom;
                [sx, sy]
            }
        };
        self.click_at(pt, alt_key)
    }

    fn handle_dispatch_action(&mut self, action: &DispatchAction) -> Result<(), ForgeAppError> {
        match action {
            DispatchAction::ProductAction { msg } => {
                self.live.dispatch_event(msg, &[])?;
            }
            DispatchAction::Selected { selection, .. } => {
                self.selection = Some(selection.clone());
                self.inspector = Some(self.build_inspector(selection));
            }
            DispatchAction::ClearedSelection => {
                self.selection = None;
                self.inspector = None;
            }
            _ => {}
        }
        Ok(())
    }

    fn build_inspector(&self, selection: &Selection) -> InspectorState {
        let mut hierarchy = Vec::new();
        let mut source_location = None;
        let mut properties = Vec::new();
        let mut readonly_reason = selection.readonly_reason.clone();

        if let Some(ref key) = selection.source_key {
            hierarchy.push(key.package.clone());
            hierarchy.push(format!("{}::{}", key.module, key.decl));
            hierarchy.extend(key.instance_path.iter().cloned());
            hierarchy.extend(key.member_path.iter().cloned());

            if let Some(entry) = self.project.source_index.get(key) {
                source_location = Some(format!(
                    "{}:{}..{}",
                    entry.span.rel_path, entry.span.start, entry.span.end
                ));
                if readonly_reason.is_none() {
                    readonly_reason = entry.readonly_reason.clone();
                }
                match &entry.kind {
                    SourceEntryKind::ViewElement { label_text, .. } => {
                        properties.push(InspectorProperty {
                            key: key.clone(),
                            label: "label".into(),
                            value_text: label_text.clone().unwrap_or_default(),
                            editable: entry.value_span.is_some(),
                        });
                    }
                    SourceEntryKind::SceneInstance { .. } => {
                        for e in &self.project.source_index.entries {
                            if e.key.decl == key.decl && e.key.instance_path == key.instance_path {
                                if let SourceEntryKind::SceneAttr {
                                    key: attr_k,
                                    value_text,
                                } = &e.kind
                                {
                                    properties.push(InspectorProperty {
                                        key: e.key.clone(),
                                        label: attr_k.clone(),
                                        value_text: value_text.clone(),
                                        editable: e.value_span.is_some(),
                                    });
                                }
                            }
                        }
                    }
                    SourceEntryKind::ModelField { ty, init_text } => {
                        properties.push(InspectorProperty {
                            key: key.clone(),
                            label: format!("init ({ty})"),
                            value_text: init_text.clone(),
                            editable: entry.value_span.is_some(),
                        });
                    }
                    _ => {}
                }
            }
        }

        InspectorState {
            selection: selection.clone(),
            hierarchy,
            source_location,
            readonly_reason,
            properties,
            prompt_buffer: String::new(),
        }
    }

    pub fn set_prompt_context(&mut self, prompt: impl Into<String>) -> Result<(), ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        if let Some(insp) = self.inspector.as_mut() {
            insp.prompt_buffer = prompt.into();
        }
        Ok(())
    }

    pub fn validate_current_selection(&self) -> Result<SourceKey, ForgeAppError> {
        let sel = self
            .selection
            .as_ref()
            .ok_or_else(|| RuntimeError::InvalidSelection("no active selection".into()))?;
        Ok(validate_selection(
            sel,
            &self.live,
            &self.project.source_index,
        )?)
    }

    /// Stage an EditIntent and launch an isolated candidate AV PreviewSession
    /// without mutating the authoritative project directory or live session.
    pub fn prepare_and_preview(
        &mut self,
        intent: EditIntent,
    ) -> Result<Observation, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        // Discard any previous unaccepted candidate cleanly.
        if let Some(mut old) = self.candidate.take() {
            old.session.close();
        }

        let cs = self.project.plan_edit(&intent)?;
        let candidate_files = self.project.preview_files_for_changeset(&cs)?;
        let mut session = PreviewSession::start(
            PreviewRequest {
                project_id: self.project.revision.project_id.clone(),
                revision_seq: self.project.revision.seq,
                candidate_files,
                candidate_assets: self.project.asset_files.clone(),
                grants: PreviewGrants::default_minimal(),
                viewport: self.viewport,
            },
            Some(self.registry.clone()),
        )?;
        let initial_observation = session.observe()?;
        self.candidate = Some(CandidatePreview {
            intent,
            changeset: cs,
            session,
            initial_observation: initial_observation.clone(),
        });
        Ok(initial_observation)
    }

    pub fn dispatch_candidate_event(
        &mut self,
        msg: &str,
        args: &[ComponentFieldValue],
    ) -> Result<Observation, ForgeAppError> {
        let cand = self
            .candidate
            .as_mut()
            .ok_or(ForgeAppError::NoPendingCandidate)?;
        Ok(cand.session.dispatch_event(msg, args)?)
    }

    pub fn reject_preview(&mut self) {
        if let Some(mut cand) = self.candidate.take() {
            cand.session.close();
        }
    }

    /// Accept the active candidate preview: commit via transactional journal,
    /// close candidate preview, and perform an explicit Stop/Run reload of live.
    pub fn accept_preview(
        &mut self,
        fault: Option<PublishFault>,
    ) -> Result<ProjectRevision, ForgeAppError> {
        let Some(mut cand) = self.candidate.take() else {
            return Err(ForgeAppError::NoPendingCandidate);
        };
        let res = self.project.apply_changeset(&cand.changeset, fault);
        cand.session.close();
        let rev = res?;
        self.restart_live_session()?;
        Ok(rev)
    }

    pub fn undo(&mut self) -> Result<UndoOutcome, ForgeAppError> {
        self.reject_preview();
        let outcome = self.project.undo()?;
        self.restart_live_session()?;
        Ok(outcome)
    }

    pub fn redo(&mut self) -> Result<UndoOutcome, ForgeAppError> {
        self.reject_preview();
        let outcome = self.project.redo()?;
        self.restart_live_session()?;
        Ok(outcome)
    }

    pub fn restart_live_session_public(&mut self) -> Result<(), ForgeAppError> {
        self.restart_live_session()
    }

    fn restart_live_session(&mut self) -> Result<(), ForgeAppError> {
        self.live.close();
        self.live = PreviewSession::start(
            PreviewRequest {
                project_id: self.project.revision.project_id.clone(),
                revision_seq: self.project.revision.seq,
                candidate_files: self.project.source_files.clone(),
                candidate_assets: self.project.asset_files.clone(),
                grants: PreviewGrants::default_minimal(),
                viewport: self.viewport,
            },
            Some(self.registry.clone()),
        )?;
        self.selection = None;
        self.inspector = None;
        Ok(())
    }

    pub fn close(mut self) {
        self.reject_preview();
        self.live.close();
    }
}
