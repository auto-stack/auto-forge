use crate::mode::{AppDispatcher, DispatchAction, InteractionMode};
use ace_av::age_component::ComponentFieldValue;
use forge_outputs::{
    build_a2r_output, build_ac_output, OutputBackend, OutputError, OutputManifest, OutputRequest,
};
use forge_project::{
    export_source_package, Changeset, EditIntent, ForgeProject, ProjectError, ProjectRevision,
    PublishFault, SourceEntryKind, SourceKey, SourcePackageError, UndoOutcome,
    SUPPORTED_SDK_VERSION,
};
use forge_runtime::live::{
    LiveAcceptOutcome, LiveEditSession, LiveError, LiveObservation, PreservationAllowlist,
};
use forge_runtime::preview::OwnerRegistry;
use forge_runtime::selection::validate_selection;
use forge_runtime::world3d::{
    World3dError, World3dOwnerTracker, World3dPickOutcome, World3dSession,
};
use forge_runtime::{
    HitElement, Observation, PreviewGrants, PreviewRequest, PreviewSession, RuntimeError,
    Selection, ViewportTransform,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectorProperty {
    pub key: SourceKey,
    pub label: String,
    pub value_text: String,
    pub editable: bool,
}

fn inspector_value(literal: &str) -> String {
    serde_json::from_str::<String>(literal).unwrap_or_else(|_| literal.to_owned())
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

    #[error(transparent)]
    Live(#[from] LiveError),

    #[error(transparent)]
    World3d(#[from] World3dError),

    #[error(transparent)]
    Output(#[from] OutputError),

    #[error(transparent)]
    SourcePackage(#[from] SourcePackageError),

    #[error("no candidate preview is currently active")]
    NoPendingCandidate,

    #[error("no incompatible schema reset is awaiting confirmation")]
    NoPendingReset,

    #[error("no 3D scene session is attached to this app session")]
    NoWorld3dAttached,

    #[error("editor action rejected in Play mode")]
    DisallowedInPlayMode,

    #[error("scope error: {0}")]
    Scope(String),

    #[error("asset workbench error: {0}")]
    AssetWorkbench(String),
}

pub struct PendingReset {
    pub changeset: Changeset,
    pub reset_scope: Vec<String>,
}

pub struct ForgeAppSession {
    pub project: ForgeProject,
    pub live: PreviewSession,
    pub live_edit: Option<LiveEditSession>,
    pub world3d: Option<World3dSession>,
    pub candidate: Option<CandidatePreview>,
    pub pending_reset: Option<PendingReset>,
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
            live_edit: None,
            world3d: None,
            candidate: None,
            pending_reset: None,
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

    pub fn build_inspector(&self, selection: &Selection) -> InspectorState {
        let mut hierarchy = Vec::new();
        let mut source_location = None;
        let mut properties = Vec::new();
        let mut readonly_reason = selection
            .readonly_reason
            .clone()
            .or_else(|| selection.is_readonly.then(|| "Read-only selection".into()));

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
                let editable = readonly_reason.is_none();
                match &entry.kind {
                    SourceEntryKind::ViewText { expr_text, .. } => {
                        properties.push(InspectorProperty {
                            key: key.clone(),
                            label: "text".into(),
                            value_text: inspector_value(expr_text),
                            editable: editable && entry.value_span.is_some(),
                        });
                    }
                    SourceEntryKind::ViewElement { tag, label_text } => {
                        if let Some(text) = label_text {
                            properties.push(InspectorProperty {
                                key: key.clone(),
                                label: if tag == "text" { "text" } else { "label" }.into(),
                                value_text: inspector_value(text),
                                editable: editable && entry.value_span.is_some(),
                            });
                        }
                        // Exact direct properties only. A container must never
                        // expose the controls nested inside it as its own fields.
                        for child in &self.project.source_index.entries {
                            let SourceEntryKind::ViewEntry {
                                key: name,
                                value_text,
                            } = &child.kind
                            else {
                                continue;
                            };
                            if child.key.module == key.module
                                && child.key.decl == key.decl
                                && child.key.instance_path == key.instance_path
                                && child.key.member_path.len() == key.member_path.len() + 1
                                && child.key.member_path.starts_with(&key.member_path)
                                && child.readonly_reason.is_none()
                                && child.value_span.is_some()
                            {
                                properties.push(InspectorProperty {
                                    key: child.key.clone(),
                                    label: name.clone(),
                                    value_text: inspector_value(value_text),
                                    editable,
                                });
                            }
                        }
                    }
                    SourceEntryKind::ViewEntry {
                        key: name,
                        value_text,
                    } => {
                        properties.push(InspectorProperty {
                            key: key.clone(),
                            label: name.clone(),
                            value_text: inspector_value(value_text),
                            editable: editable && entry.value_span.is_some(),
                        });
                    }
                    SourceEntryKind::SceneInstance { .. } => {
                        for e in &self.project.source_index.entries {
                            if e.key.module == key.module
                                && e.key.decl == key.decl
                                && e.key.instance_path == key.instance_path
                            {
                                if let SourceEntryKind::SceneAttr {
                                    key: attr_k,
                                    value_text,
                                } = &e.kind
                                {
                                    properties.push(InspectorProperty {
                                        key: e.key.clone(),
                                        label: attr_k.clone(),
                                        value_text: inspector_value(value_text),
                                        editable: editable && e.value_span.is_some(),
                                    });
                                }
                            }
                        }
                    }
                    SourceEntryKind::ModelField { ty, init_text } => {
                        properties.push(InspectorProperty {
                            key: key.clone(),
                            label: format!("init ({ty})"),
                            value_text: inspector_value(init_text),
                            editable: editable && entry.value_span.is_some(),
                        });
                    }
                    _ => {}
                }
            } else {
                readonly_reason = Some("No unambiguous source mapping for this component".into());
            }
        } else if readonly_reason.is_none() {
            readonly_reason = Some("No source mapping for this component".into());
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
        self.pending_reset = None;
    }

    /// Initializes or returns the live state-preserving session for Widget applications.
    pub fn enable_live_editing(
        &mut self,
        allowlist: PreservationAllowlist,
        dispatch_start: bool,
    ) -> Result<&mut LiveEditSession, ForgeAppError> {
        if self.live_edit.is_none() {
            let live_edit = LiveEditSession::open(
                &self.project,
                allowlist,
                self.registry.clone(),
                dispatch_start,
            )?;
            self.live_edit = Some(live_edit);
        }
        Ok(self.live_edit.as_mut().expect("live_edit just initialized"))
    }

    /// Dispatches a live product event to the unified `LiveEditSession` (preserving
    /// live state across upcoming compatible swaps) and keeps `PreviewSession` synced.
    pub fn dispatch_live_event(
        &mut self,
        msg: &str,
        args: &[ComponentFieldValue],
    ) -> Result<LiveObservation, ForgeAppError> {
        if self.live_edit.is_none() {
            self.enable_live_editing(PreservationAllowlist::default_app_and_game(), false)?;
        }
        let obs = self
            .live_edit
            .as_mut()
            .expect("live_edit active")
            .dispatch_live(msg, args)?;
        let _ = self.live.dispatch_event(msg, args);
        Ok(obs)
    }

    pub fn live_observation(&mut self) -> Result<LiveObservation, ForgeAppError> {
        if self.live_edit.is_none() {
            self.enable_live_editing(PreservationAllowlist::default_app_and_game(), false)?;
        }
        Ok(self
            .live_edit
            .as_mut()
            .expect("live_edit active")
            .observe()?)
    }

    /// Accepts the active candidate preview through `LiveEditSession`:
    /// - Compatible edits swap at frame boundary preserving allowlisted state without Stop/Run;
    /// - Incompatible edits return `NeedsResetConfirmation` keeping the previous session live.
    pub fn accept_preview_live(
        &mut self,
        fault: Option<PublishFault>,
    ) -> Result<LiveAcceptOutcome, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let Some(mut cand) = self.candidate.take() else {
            return Err(ForgeAppError::NoPendingCandidate);
        };
        cand.session.close();
        let (_, outcome) = self.apply_changeset_with_live_edit(cand.changeset, fault)?;
        Ok(outcome)
    }

    pub fn apply_changeset_live(
        &mut self,
        changeset: Changeset,
        fault: Option<PublishFault>,
    ) -> Result<LiveAcceptOutcome, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let (_, outcome) = self.apply_changeset_with_live_edit(changeset, fault)?;
        Ok(outcome)
    }

    pub(crate) fn apply_changeset_with_live_edit(
        &mut self,
        changeset: Changeset,
        fault: Option<PublishFault>,
    ) -> Result<(bool, LiveAcceptOutcome), ForgeAppError> {
        if self.live_edit.is_none() {
            self.enable_live_editing(PreservationAllowlist::default_app_and_game(), false)?;
        }
        let cand_files = self.project.preview_files_for_changeset(&changeset)?;
        let live_edit = self.live_edit.as_mut().expect("live_edit active");
        live_edit.begin_candidate_preview(&cand_files, &self.project.asset_files, false)?;
        let outcome =
            live_edit.accept_preview_at_frame_boundary(&mut self.project, &changeset, fault)?;

        match &outcome {
            LiveAcceptOutcome::Swapped { .. } => {
                self.pending_reset = None;
                self.restart_live_session()?;
                Ok((true, outcome))
            }
            LiveAcceptOutcome::NeedsResetConfirmation { reset_scope, .. } => {
                self.pending_reset = Some(PendingReset {
                    changeset,
                    reset_scope: reset_scope.clone(),
                });
                Ok((false, outcome))
            }
        }
    }

    pub fn confirm_incompatible_reset(
        &mut self,
        fault: Option<PublishFault>,
        dispatch_start: bool,
    ) -> Result<LiveObservation, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let Some(pending) = self.pending_reset.take() else {
            return Err(ForgeAppError::NoPendingReset);
        };
        if self.live_edit.is_none() {
            self.enable_live_editing(PreservationAllowlist::default_app_and_game(), false)?;
        }
        let obs = self
            .live_edit
            .as_mut()
            .expect("live_edit active")
            .confirm_explicit_reset(&mut self.project, &pending.changeset, fault, dispatch_start)?;
        self.restart_live_session()?;
        Ok(obs)
    }

    pub fn cancel_incompatible_reset(&mut self) {
        self.pending_reset = None;
        if let Some(le) = self.live_edit.as_mut() {
            le.cancel_pending_preview();
        }
    }

    pub fn undo_live(&mut self) -> Result<LiveObservation, ForgeAppError> {
        self.reject_preview();
        if self.live_edit.is_none() {
            self.enable_live_editing(PreservationAllowlist::default_app_and_game(), false)?;
        }
        let obs = self
            .live_edit
            .as_mut()
            .expect("live_edit active")
            .undo_preserving_live_state(&mut self.project)?;
        self.restart_live_session()?;
        Ok(obs)
    }

    pub fn redo_live(&mut self) -> Result<LiveObservation, ForgeAppError> {
        self.reject_preview();
        if self.live_edit.is_none() {
            self.enable_live_editing(PreservationAllowlist::default_app_and_game(), false)?;
        }
        let obs = self
            .live_edit
            .as_mut()
            .expect("live_edit active")
            .redo_preserving_live_state(&mut self.project)?;
        self.restart_live_session()?;
        Ok(obs)
    }

    /// Attaches a unified `World3dSession` backed by this session's current `ForgeProject`.
    pub fn attach_world3d(&mut self, tracker: &World3dOwnerTracker) -> Result<(), ForgeAppError> {
        if let Some(mut old) = self.world3d.take() {
            old.close();
        }
        let world = World3dSession::open(
            &self.project.revision.project_id,
            self.project.revision.seq,
            &self.project.source_files,
            &self.project.asset_files,
            &self.project.source_index,
            tracker,
        )?;
        self.world3d = Some(world);
        Ok(())
    }

    /// Routes a 3D viewport pointer pick under unified `InteractionMode`:
    /// Edit/Create updates selection & inspector (Play disallows editing picks).
    pub fn pick_world3d(
        &mut self,
        pointer_logical: [f32; 2],
        expected_revision: u64,
        is_navigating: bool,
    ) -> Result<World3dPickOutcome, ForgeAppError> {
        if self.dispatcher.mode == InteractionMode::Play {
            return Err(ForgeAppError::DisallowedInPlayMode);
        }
        let Some(world) = self.world3d.as_ref() else {
            return Err(ForgeAppError::NoWorld3dAttached);
        };
        let outcome =
            world.pick_at_logical_point(pointer_logical, expected_revision, is_navigating)?;
        if let World3dPickOutcome::Instance {
            ref instance_name,
            ref source_key,
            ..
        } = outcome
        {
            let sel = Selection {
                project_id: self.project.revision.project_id.clone(),
                revision_seq: self.project.revision.seq,
                session_id: self.live.session_id,
                frame_seq: world.revision_seq,
                source_key: Some(source_key.clone()),
                instance_path: vec![instance_name.clone()],
                is_readonly: false,
                readonly_reason: None,
            };
            self.inspector = Some(self.build_inspector(&sel));
            self.selection = Some(sel);
        }
        Ok(outcome)
    }

    /// Exports the current project via `forge.source-package/1` and `forge-outputs`
    /// (enforcing pending-slot gates and leaving last-good output untouched on failure).
    #[allow(clippy::too_many_arguments)]
    pub fn export_product(
        &self,
        backend: OutputBackend,
        output_root: &Path,
        ac_text_runtime_lib: Option<PathBuf>,
        grants: Vec<String>,
        asset_licenses: &BTreeMap<String, (String, String)>,
        simulate_publish_fault: bool,
    ) -> Result<OutputManifest, ForgeAppError> {
        let stage = TempDir::new().map_err(RuntimeError::Io)?;
        let pkg_dir = stage.path().join("source_pkg");
        export_source_package(&self.project, asset_licenses, &grants, &pkg_dir)?;
        let req = OutputRequest {
            source_package_dir: pkg_dir,
            output_root: output_root.to_path_buf(),
            backend,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants,
            ac_text_runtime_lib,
            rustc_path: None,
            simulate_publish_fault,
        };
        let manifest = match backend {
            OutputBackend::Ac => build_ac_output(&req)?,
            OutputBackend::A2r => build_a2r_output(&req)?,
            OutputBackend::Av => {
                return Err(ForgeAppError::Output(OutputError::BuildFailed {
                    backend: "av".into(),
                    reason:
                        "export_product requires OutputBackend::Ac or OutputBackend::A2r; AV runs in-session"
                            .into(),
                }));
            }
        };
        Ok(manifest)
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
        self.pending_reset = None;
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
        if let Some(le) = self.live_edit.take() {
            le.close();
        }
        if let Some(mut w) = self.world3d.take() {
            w.close();
        }
        self.live.close();
    }
}
