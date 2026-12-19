//! PLAN-007: Interactive 3D creation coordinator — connects 3D home entry slot (006),
//! real LLM proposals (002), ordinary `.at` source edits & undo/redo (001), and frozen-frame
//! raycast instance picking (`forge_runtime::world3d`).

use crate::mode::InteractionMode;
use crate::progressive::{
    resolve_slot_binding, CreationSlot, ProjectMemoryStore, SlotBindingState,
};
use crate::session::{ForgeAppError, ForgeAppSession};
use forge_agent::policy::{validate_proposal, ProposalPolicy};
use forge_agent::protocol::{AgentError, ContextSnapshot, Proposal, TargetScope};
use forge_agent::provider::{AgentPort, CancelToken, ProviderReply};
use forge_project::model::sha256_hex;
use forge_project::{
    Changeset, FileEdit, FileEditKind, ForgeProject, ProjectError, ProjectRevision, PublishFault,
    SourceKey, UndoOutcome,
};
use forge_runtime::world3d::{
    parse_world3d_source, AuthorizedMeshAssetSpec, World3dError, World3dOwnerTracker,
    World3dPickOutcome, World3dSceneConfig, World3dSession, LIGHTHOUSE_MESH_ASSET_REL,
};
use forge_runtime::{
    LanguagePort, Observation, PreviewGrants, PreviewRequest, PreviewSession, RuntimeError,
    SourceDiagnostic, ViewportTransform,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct World3dFieldDiff {
    pub field: String,
    pub old_value: String,
    pub new_value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct World3dPreviewDiff {
    pub scope_label: String,
    pub target_instance: Option<String>,
    pub field_diffs: Vec<World3dFieldDiff>,
    pub affected_files: Vec<String>,
    pub shared_asset_hashes_unchanged: bool,
}

pub struct World3dPendingEdit {
    pub base_revision: ProjectRevision,
    pub changeset: Changeset,
    pub preview: PreviewSession,
    pub candidate_world: World3dSession,
    pub preview_observation: Observation,
    pub diff: World3dPreviewDiff,
}

impl World3dPendingEdit {
    pub fn cancel(mut self) {
        self.preview.close();
        self.candidate_world.close();
    }
}

#[derive(Debug, Error)]
pub enum World3dAppError {
    #[error("edit disallowed in Play mode")]
    DisallowedInPlayMode,

    #[error("no valid editable 3D instance is currently selected")]
    NoSelectedInstance,

    #[error("proposal rejected for scope violation: {0}")]
    ScopeViolation(String),

    #[error("proposal rejected: no observable change to `{0}`")]
    NoObservableChange(String),

    #[error("request `{0}` cancelled")]
    Cancelled(String),

    #[error(transparent)]
    World(#[from] World3dError),

    #[error(transparent)]
    Agent(#[from] AgentError),

    #[error(transparent)]
    Runtime(#[from] RuntimeError),

    #[error(transparent)]
    Project(#[from] ProjectError),

    #[error(transparent)]
    App(#[from] ForgeAppError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub fn dusk_island_unbound_source() -> String {
    r#"// Ordinary AutoUI Dusk Island 3D Scene (pending initial slot confirmation)
widget App {
    msg {
        EnterGame
        SelectIsland
        MoveFromSpawn
    }

    model {
        var slot_bound bool = false
        var title str = "Untitled Dusk Island 3D"
        var scene_name str = "DuskIsland"
        var ground_pos str = "0.0,-0.5,-6.0"
        var ground_size str = "24.0,1.0,24.0"
        var spawn_pos str = "0.0,2.0,10.0"
        var camera_eye str = "0.0,2.0,10.0"
        var camera_target str = "0.0,1.0,-6.0"
        var lighthouse_a_height int = 2
        var lighthouse_a_pos str = "-3.0,0.0,-6.0"
        var lighthouse_a_mesh str = "assets/lighthouse.mesh.json"
        var lighthouse_b_height int = 2
        var lighthouse_b_pos str = "3.0,0.0,-6.0"
        var lighthouse_b_mesh str = "assets/lighthouse.mesh.json"
        var sunset_sun_color str = "255,165,110"
        var sunset_sun_warmth int = 60
        var sky_tint str = "dusk-horizon"
        var status_text str = "Awaiting first 3D scene (pending 006)"
        var entry_count int = 0
    }

    view {
        col {
            text `Scene: ${.scene_name} (${.title})`
            text `Lighthouse A height: ${.lighthouse_a_height}`
            text `Lighthouse B height: ${.lighthouse_b_height}`
            text `Sunset warmth: ${.sunset_sun_warmth} rgb(${.sunset_sun_color})`
            button "进入游戏" { onclick: .EnterGame }
            button "从出生点移动" { onclick: .MoveFromSpawn }
            text `Status: ${.status_text}`
            style: "gap-3 p-4"
        }
    }

    on {
        .EnterGame -> {
            .entry_count += 1
            .status_text = "Entering DuskIsland 3D"
        }
        .SelectIsland -> {
            .status_text = "Island selected"
        }
        .MoveFromSpawn -> {
            .camera_eye = "1.5,2.2,6.0"
            .status_text = "Moved camera from spawn"
        }
    }
}
"#
    .into()
}

pub fn dusk_island_bound_source() -> String {
    dusk_island_unbound_source()
        .replace("var slot_bound bool = false", "var slot_bound bool = true")
        .replace(
            "Awaiting first 3D scene (pending 006)",
            "Dusk Island active (2 lighthouses)",
        )
}

/// Initializes a 3D ordinary `.at` Forge project with authorized shared mesh asset on disk.
pub fn init_dusk_island_project(
    root: &Path,
    unbound: bool,
    tracker: &World3dOwnerTracker,
) -> Result<(ForgeAppSession, World3dSession), World3dAppError> {
    fs::create_dir_all(root.join("src/front"))?;
    fs::create_dir_all(root.join("assets"))?;
    let src = if unbound {
        dusk_island_unbound_source()
    } else {
        dusk_island_bound_source()
    };
    fs::write(root.join("src/front/app.at"), src)?;
    let mesh_bytes = AuthorizedMeshAssetSpec::default().to_json_bytes();
    fs::write(root.join(LIGHTHOUSE_MESH_ASSET_REL), mesh_bytes)?;

    let session = ForgeAppSession::open(root)?;
    let world = World3dSession::open(
        &session.project.revision.project_id,
        session.project.revision.seq,
        &session.project.source_files,
        &session.project.asset_files,
        &session.project.source_index,
        tracker,
    )?;
    Ok((session, world))
}

/// Reopens a saved 3D project from disk and reconstructs both `ForgeAppSession` and `World3dSession`.
pub fn reopen_world3d_project(
    root: &Path,
    tracker: &World3dOwnerTracker,
) -> Result<(ForgeAppSession, World3dSession), World3dAppError> {
    let session = ForgeAppSession::open(root)?;
    let world = World3dSession::open(
        &session.project.revision.project_id,
        session.project.revision.seq,
        &session.project.source_files,
        &session.project.asset_files,
        &session.project.source_index,
        tracker,
    )?;
    Ok((session, world))
}

pub struct World3dCoordinator {
    pub policy: ProposalPolicy,
    pub max_repair_attempts: u32,
}

impl Default for World3dCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl World3dCoordinator {
    pub fn new() -> Self {
        Self {
            policy: ProposalPolicy::default(),
            max_repair_attempts: 3,
        }
    }

    pub fn home_enter_slot(project: &ForgeProject) -> CreationSlot {
        CreationSlot {
            project_id: project.revision.project_id.clone(),
            revision_seq: project.revision.seq,
            owner_key: SourceKey::new(
                &project.revision.project_id,
                "app",
                "App",
                vec![],
                vec!["on".into(), "EnterGame".into()],
            ),
            action: "EnterGame".into(),
            target_kind: "game-3d".into(),
        }
    }

    pub fn is_first_scene_bound(project: &ForgeProject) -> bool {
        let slot = Self::home_enter_slot(project);
        matches!(
            resolve_slot_binding(project, &slot),
            SlotBindingState::Bound { .. }
        )
    }

    /// Generates the first Dusk Island 3D scene from the unbound 3D home slot via live LLM,
    /// previews it in isolated AV + 3D session, and returns a pending edit ready for `accept_edit`.
    #[allow(clippy::too_many_arguments)]
    pub fn propose_first_scene(
        &self,
        session: &ForgeAppSession,
        memory: &ProjectMemoryStore,
        provider: &dyn AgentPort,
        user_description: &str,
        tracker: &World3dOwnerTracker,
        cancel: &CancelToken,
    ) -> Result<World3dPendingEdit, World3dAppError> {
        if session.dispatcher.mode == InteractionMode::Play {
            return Err(World3dAppError::DisallowedInPlayMode);
        }
        let project = &session.project;
        let base_rev = project.revision.clone();
        let prefs = memory.valid_preferences_for_context(project);
        let orig_cfg = parse_world3d_source(
            &base_rev.project_id,
            &project.source_files,
            &project.source_index,
        )?;

        let prompt = format!(
            "User request for initial 3D Dusk Island scene: {user_description}\n\
             Task: Update `src/front/app.at` in place so `var slot_bound bool = true` and `var status_text str` describes Dusk Island with two shared-mesh lighthouses (`lighthouse_a`, `lighthouse_b`), ground, spawn, and sunset lighting. Keep ALL model variable names (`ground_pos`, `ground_size`, `spawn_pos`, `camera_eye`, `camera_target`, `lighthouse_a_height`, `lighthouse_a_pos`, `lighthouse_a_mesh`, `lighthouse_b_height`, `lighthouse_b_pos`, `lighthouse_b_mesh`, `sunset_sun_color`, `sunset_sun_warmth`, `sky_tint`) intact."
        );

        let pending = self.run_proposal_loop(
            session,
            provider,
            TargetScope::ProjectWide { confirmed: true },
            "DuskIsland",
            &prompt,
            prefs,
            tracker,
            cancel,
            |cand_files, cand_assets| {
                let cfg =
                    parse_world3d_source(&base_rev.project_id, cand_files, &project.source_index)
                        .map_err(|e| e.to_string())?;
                if !cfg.slot_bound {
                    return Err("Must set `var slot_bound bool = true` in src/front/app.at".into());
                }
                if !cand_assets.contains_key(LIGHTHOUSE_MESH_ASSET_REL) {
                    return Err("Shared lighthouse mesh asset missing".into());
                }
                Ok(build_diff(
                    "First Scene (DuskIsland 3D)",
                    None,
                    &orig_cfg,
                    &cfg,
                    true,
                    vec!["src/front/app.at".into()],
                ))
            },
        )?;
        Ok(pending)
    }

    /// Natural-language edit on the currently picked 3D instance (e.g. "把这座灯塔调高一倍"),
    /// strictly enforcing sibling & shared-mesh isolation before preview acceptance.
    pub fn propose_instance_edit(
        &self,
        session: &ForgeAppSession,
        picked: &World3dPickOutcome,
        provider: &dyn AgentPort,
        user_prompt: &str,
        tracker: &World3dOwnerTracker,
        cancel: &CancelToken,
    ) -> Result<World3dPendingEdit, World3dAppError> {
        if session.dispatcher.mode == InteractionMode::Play {
            return Err(World3dAppError::DisallowedInPlayMode);
        }
        let World3dPickOutcome::Instance {
            instance_name,
            source_key,
            mesh_sha256,
            ..
        } = picked
        else {
            return Err(World3dAppError::NoSelectedInstance);
        };

        let is_b = instance_name == "lighthouse_b";
        let is_a = instance_name == "lighthouse_a";
        if !is_a && !is_b {
            return Err(World3dAppError::ScopeViolation(format!(
                "instance `{instance_name}` height editing is only defined for lighthouse instances"
            )));
        }
        let orig_cfg = parse_world3d_source(
            &session.project.revision.project_id,
            &session.project.source_files,
            &session.project.source_index,
        )?;

        let target_field = if is_b {
            "lighthouse_b_height"
        } else {
            "lighthouse_a_height"
        };
        let target_val = if is_b {
            orig_cfg.lighthouse_b_height
        } else {
            orig_cfg.lighthouse_a_height
        };
        let sibling_field = if is_b {
            "lighthouse_a_height"
        } else {
            "lighthouse_b_height"
        };

        let prompt = format!(
            "Selected single instance `{instance_name}` (source field `{target_field}`, current integer value `{target_val}`).\n\
             User request: {user_prompt}\n\
             STRICT RULE: ONLY modify `var {target_field} int = ...` (e.g., doubling {target_val} -> {} when doubling height). DO NOT change `{sibling_field}`, sibling positions, or asset paths!",
            target_val * 2
        );

        let instance_name_owned = instance_name.clone();
        let mesh_sha_orig = mesh_sha256.clone();

        self.run_proposal_loop(
            session,
            provider,
            TargetScope::SingleInstance {
                key: source_key.clone(),
            },
            "DuskIsland",
            &prompt,
            vec![],
            tracker,
            cancel,
            move |cand_files, _cand_assets| {
                let cfg = parse_world3d_source(
                    &session.project.revision.project_id,
                    cand_files,
                    &session.project.source_index,
                )
                .map_err(|e| e.to_string())?;
                if is_b {
                    if cfg.lighthouse_a_height != orig_cfg.lighthouse_a_height
                        || cfg.lighthouse_a_pos != orig_cfg.lighthouse_a_pos
                        || cfg.lighthouse_a_mesh != orig_cfg.lighthouse_a_mesh
                    {
                        return Err("Single-instance edit leaked to sibling `lighthouse_a`!".into());
                    }
                    if cfg.lighthouse_b_height == orig_cfg.lighthouse_b_height {
                        return Err(format!(
                            "Did not modify `var lighthouse_b_height int` (still {})",
                            cfg.lighthouse_b_height
                        ));
                    }
                } else {
                    if cfg.lighthouse_b_height != orig_cfg.lighthouse_b_height
                        || cfg.lighthouse_b_pos != orig_cfg.lighthouse_b_pos
                        || cfg.lighthouse_b_mesh != orig_cfg.lighthouse_b_mesh
                    {
                        return Err("Single-instance edit leaked to sibling `lighthouse_b`!".into());
                    }
                    if cfg.lighthouse_a_height == orig_cfg.lighthouse_a_height {
                        return Err("Did not modify `var lighthouse_a_height int`".into());
                    }
                }
                Ok(build_diff(
                    &format!("Instance `{instance_name_owned}`"),
                    Some(instance_name_owned.clone()),
                    &orig_cfg,
                    &cfg,
                    !mesh_sha_orig.is_empty(),
                    vec!["src/front/app.at".into()],
                ))
            },
        )
    }

    /// Manual property edit (e.g. moving `lighthouse_b_pos` via Inspector without touching sibling A).
    pub fn preview_manual_position_edit(
        &self,
        session: &ForgeAppSession,
        picked: &World3dPickOutcome,
        new_pos: [f32; 3],
        tracker: &World3dOwnerTracker,
    ) -> Result<World3dPendingEdit, World3dAppError> {
        if session.dispatcher.mode == InteractionMode::Play {
            return Err(World3dAppError::DisallowedInPlayMode);
        }
        let World3dPickOutcome::Instance {
            instance_name,
            mesh_sha256,
            ..
        } = picked
        else {
            return Err(World3dAppError::NoSelectedInstance);
        };
        let is_b = instance_name == "lighthouse_b";
        let is_a = instance_name == "lighthouse_a";
        if !is_a && !is_b {
            return Err(World3dAppError::ScopeViolation(format!(
                "manual position edit requires lighthouse_a or lighthouse_b, got `{instance_name}`"
            )));
        }

        let orig_cfg = parse_world3d_source(
            &session.project.revision.project_id,
            &session.project.source_files,
            &session.project.source_index,
        )?;
        let field = if is_b {
            "lighthouse_b_pos"
        } else {
            "lighthouse_a_pos"
        };
        let old_pos = if is_b {
            orig_cfg.lighthouse_b_pos
        } else {
            orig_cfg.lighthouse_a_pos
        };
        let old_decl = format!(
            "var {field} str = \"{:.1},{:.1},{:.1}\"",
            old_pos[0], old_pos[1], old_pos[2]
        );
        let new_decl = format!(
            "var {field} str = \"{:.1},{:.1},{:.1}\"",
            new_pos[0], new_pos[1], new_pos[2]
        );

        let orig_src = session
            .project
            .source_files
            .get("src/front/app.at")
            .ok_or_else(|| World3dAppError::NoObservableChange(field.into()))?;
        let new_src = orig_src.replace(&old_decl, &new_decl);
        if &new_src == orig_src {
            return Err(World3dAppError::NoObservableChange(format!(
                "could not locate `{old_decl}`"
            )));
        }

        let mut cand_files = session.project.source_files.clone();
        cand_files.insert("src/front/app.at".into(), new_src.clone());
        let base_rev = session.project.revision.clone();
        let changeset = Changeset {
            base_revision: base_rev.clone(),
            description: format!("Manual move `{instance_name}` position"),
            edits: vec![FileEdit {
                rel_path: "src/front/app.at".into(),
                kind: FileEditKind::Modify,
                new_bytes: new_src.into_bytes(),
                expected_base_sha: base_rev.files.get("src/front/app.at").cloned(),
            }],
            assets: vec![],
            commit_token: format!("manual-w3d-rev{}", base_rev.seq),
        };

        let cand_cfg = parse_world3d_source(
            &base_rev.project_id,
            &cand_files,
            &session.project.source_index,
        )?;
        let diff = build_diff(
            &format!("Manual Transform `{instance_name}`"),
            Some(instance_name.clone()),
            &orig_cfg,
            &cand_cfg,
            !mesh_sha256.is_empty(),
            vec!["src/front/app.at".into()],
        );

        self.build_pending_preview(session, changeset, cand_files, diff, tracker)
    }

    /// Scene-level lighting edit (e.g. "将夕阳调暖") scoped to named directional light `sunset_sun`.
    pub fn propose_lighting_edit(
        &self,
        session: &ForgeAppSession,
        provider: &dyn AgentPort,
        user_prompt: &str,
        tracker: &World3dOwnerTracker,
        cancel: &CancelToken,
    ) -> Result<World3dPendingEdit, World3dAppError> {
        if session.dispatcher.mode == InteractionMode::Play {
            return Err(World3dAppError::DisallowedInPlayMode);
        }
        let project = &session.project;
        let orig_cfg = parse_world3d_source(
            &project.revision.project_id,
            &project.source_files,
            &project.source_index,
        )?;
        // The runtime can display a light with defaults or a single fallback
        // binding. Editing requires both exact model members of the scene.
        let light_keys = ["sunset_sun_color", "sunset_sun_warmth"]
            .into_iter()
            .map(|field| {
                SourceKey::new(
                    &project.revision.project_id,
                    "app",
                    "App",
                    vec![],
                    vec!["model".into(), field.into()],
                )
            })
            .collect();
        let prompt = format!(
            "Scene-level lighting request for named light `sunset_sun` (current color `{},{},{}`, current warmth `{}`): {user_prompt}\n\
             STRICT RULE: ONLY modify `var sunset_sun_color str` (warmer orange/amber RGB) and/or `var sunset_sun_warmth int` (higher warmth integer, e.g. 90). Do NOT alter lighthouse heights or positions.",
            orig_cfg.sunset_sun.color_rgb[0],
            orig_cfg.sunset_sun.color_rgb[1],
            orig_cfg.sunset_sun.color_rgb[2],
            orig_cfg.sunset_sun.warmth
        );

        self.run_proposal_loop(
            session,
            provider,
            TargetScope::ExplicitCollection {
                keys: light_keys,
                confirmed: true,
            },
            "DuskIsland/sunset_sun",
            &prompt,
            vec![],
            tracker,
            cancel,
            move |cand_files, _cand_assets| {
                let cfg = parse_world3d_source(
                    &session.project.revision.project_id,
                    cand_files,
                    &session.project.source_index,
                )
                .map_err(|e| e.to_string())?;
                if cfg.lighthouse_a_height != orig_cfg.lighthouse_a_height
                    || cfg.lighthouse_b_height != orig_cfg.lighthouse_b_height
                {
                    return Err("Lighting edit must not change lighthouse geometry".into());
                }
                if cfg.sunset_sun.warmth == orig_cfg.sunset_sun.warmth
                    && cfg.sunset_sun.color_rgb == orig_cfg.sunset_sun.color_rgb
                {
                    return Err("Did not modify `sunset_sun_warmth` or `sunset_sun_color`".into());
                }
                Ok(build_diff(
                    "Scene Light `sunset_sun`",
                    Some("sunset_sun".into()),
                    &orig_cfg,
                    &cfg,
                    true,
                    vec!["src/front/app.at".into()],
                ))
            },
        )
    }

    pub fn accept_pending_edit(
        &self,
        session: &mut ForgeAppSession,
        mut pending: World3dPendingEdit,
        fault: Option<PublishFault>,
        tracker: &World3dOwnerTracker,
    ) -> Result<(ProjectRevision, World3dSession), World3dAppError> {
        if session.dispatcher.mode == InteractionMode::Play {
            return Err(World3dAppError::DisallowedInPlayMode);
        }
        pending.preview.close();
        pending.candidate_world.close();

        let rev = session.project.apply_changeset(&pending.changeset, fault)?;
        session.restart_live_session_public()?;
        let world = World3dSession::open(
            &session.project.revision.project_id,
            session.project.revision.seq,
            &session.project.source_files,
            &session.project.asset_files,
            &session.project.source_index,
            tracker,
        )?;
        Ok((rev, world))
    }

    pub fn undo(
        &self,
        session: &mut ForgeAppSession,
        tracker: &World3dOwnerTracker,
    ) -> Result<(UndoOutcome, World3dSession), World3dAppError> {
        let rev = session.undo()?;
        let world = World3dSession::open(
            &session.project.revision.project_id,
            session.project.revision.seq,
            &session.project.source_files,
            &session.project.asset_files,
            &session.project.source_index,
            tracker,
        )?;
        Ok((rev, world))
    }

    pub fn redo(
        &self,
        session: &mut ForgeAppSession,
        tracker: &World3dOwnerTracker,
    ) -> Result<(UndoOutcome, World3dSession), World3dAppError> {
        let rev = session.redo()?;
        let world = World3dSession::open(
            &session.project.revision.project_id,
            session.project.revision.seq,
            &session.project.source_files,
            &session.project.asset_files,
            &session.project.source_index,
            tracker,
        )?;
        Ok((rev, world))
    }

    #[allow(clippy::too_many_arguments)]
    fn run_proposal_loop<F>(
        &self,
        session: &ForgeAppSession,
        provider: &dyn AgentPort,
        scope: TargetScope,
        page_or_scene: &str,
        prompt: &str,
        confirmed_prefs: Vec<String>,
        tracker: &World3dOwnerTracker,
        cancel: &CancelToken,
        check_candidate: F,
    ) -> Result<World3dPendingEdit, World3dAppError>
    where
        F: Fn(
            &BTreeMap<String, String>,
            &BTreeMap<String, Vec<u8>>,
        ) -> Result<World3dPreviewDiff, String>,
    {
        let project = &session.project;
        let base_rev = project.revision.clone();
        // Reject missing, ambiguous or read-only targets before calling the
        // provider. Validation below still checks the patch against the full project.
        let paths = forge_agent::context_paths(project, &scope)?;
        let authorized_files = project
            .source_files
            .iter()
            .filter(|(path, _)| paths.contains(*path))
            .map(|(path, src)| (path.clone(), src.clone()))
            .collect();
        let mut diagnostics: Vec<SourceDiagnostic> = Vec::new();
        let mut attempt = 0;

        let request_id = crate::progressive::creation_id("w3d", base_rev.seq);
        loop {
            let ctx = ContextSnapshot::build(
                &base_rev.project_id,
                base_rev.clone(),
                format!("{request_id}-att{attempt}"),
                page_or_scene,
                session.selection.clone(),
                scope.clone(),
                &authorized_files,
                diagnostics.clone(),
                confirmed_prefs.clone(),
            );

            let mut events = Vec::new();
            let reply = provider.propose(&ctx.request_id, &ctx, prompt, cancel, &mut |evt| {
                events.push(evt)
            })?;
            if cancel.is_cancelled() {
                return Err(World3dAppError::Cancelled(ctx.request_id));
            }
            let prop: Proposal = match reply {
                ProviderReply::Cancelled => return Err(World3dAppError::Cancelled(ctx.request_id)),
                ProviderReply::Clarify(q) => {
                    return Err(World3dAppError::Agent(AgentError::ClarificationRequired(
                        q.prompt,
                    )));
                }
                ProviderReply::Proposed(p) => p,
            };

            let changeset = match validate_proposal(
                &project.roots.root,
                &base_rev,
                &project.source_files,
                &project.source_index,
                &ctx,
                &prop,
                &self.policy,
            ) {
                Ok(cs) => cs,
                Err(e) => {
                    if attempt < self.max_repair_attempts {
                        attempt += 1;
                        diagnostics = vec![SourceDiagnostic {
                            rel_path: "src/front/app.at".into(),
                            stage: "policy".into(),
                            code: "forge.scope-or-policy".into(),
                            start: 0,
                            end: 0,
                            message: e.to_string(),
                        }];
                        continue;
                    }
                    return Err(World3dAppError::Agent(e));
                }
            };

            let mut cand_files = project.source_files.clone();
            for edit in &changeset.edits {
                cand_files.insert(
                    edit.rel_path.clone(),
                    String::from_utf8_lossy(&edit.new_bytes).into_owned(),
                );
            }
            let mut cand_assets = project.asset_files.clone();
            for a in &changeset.assets {
                cand_assets.insert(a.rel_path.clone(), a.new_bytes.clone());
            }

            if !cand_assets.is_empty() && cand_assets != project.asset_files {
                // Reject asset mutation during source/instance edits.
                if let Some(orig) = project.asset_files.get(LIGHTHOUSE_MESH_ASSET_REL) {
                    if cand_assets.get(LIGHTHOUSE_MESH_ASSET_REL) != Some(orig) {
                        return Err(World3dAppError::ScopeViolation(
                            "instance edit must not overwrite shared mesh asset".into(),
                        ));
                    }
                }
            }

            if let Err(diags) = LanguagePort::verify_project(&cand_files) {
                if attempt < self.max_repair_attempts {
                    attempt += 1;
                    diagnostics = diags;
                    continue;
                }
                return Err(World3dAppError::Runtime(RuntimeError::CompileFailed(diags)));
            }

            let diff = match check_candidate(&cand_files, &cand_assets) {
                Ok(d) => d,
                Err(reason) => {
                    if attempt < self.max_repair_attempts {
                        attempt += 1;
                        diagnostics = vec![SourceDiagnostic {
                            rel_path: "src/front/app.at".into(),
                            stage: "semantic".into(),
                            code: "forge.world3d-constraint".into(),
                            start: 0,
                            end: 0,
                            message: reason,
                        }];
                        continue;
                    }
                    return Err(World3dAppError::ScopeViolation(reason));
                }
            };

            return self.build_pending_preview(session, changeset, cand_files, diff, tracker);
        }
    }

    fn build_pending_preview(
        &self,
        session: &ForgeAppSession,
        changeset: Changeset,
        cand_files: BTreeMap<String, String>,
        diff: World3dPreviewDiff,
        tracker: &World3dOwnerTracker,
    ) -> Result<World3dPendingEdit, World3dAppError> {
        let project = &session.project;
        let mut preview = PreviewSession::start(
            PreviewRequest {
                project_id: project.revision.project_id.clone(),
                revision_seq: project.revision.seq + 1,
                candidate_files: cand_files.clone(),
                candidate_assets: project.asset_files.clone(),
                grants: PreviewGrants::default_minimal(),
                viewport: ViewportTransform::default(),
            },
            Some(session.registry.clone()),
        )?;
        let obs = preview.observe()?;
        let candidate_world = World3dSession::open(
            &project.revision.project_id,
            project.revision.seq + 1,
            &cand_files,
            &project.asset_files,
            &project.source_index,
            tracker,
        )?;
        Ok(World3dPendingEdit {
            base_revision: project.revision.clone(),
            changeset,
            preview,
            candidate_world,
            preview_observation: obs,
            diff,
        })
    }
}

fn build_diff(
    scope_label: &str,
    target_instance: Option<String>,
    old_cfg: &World3dSceneConfig,
    new_cfg: &World3dSceneConfig,
    shared_asset_hashes_unchanged: bool,
    affected_files: Vec<String>,
) -> World3dPreviewDiff {
    let mut diffs = Vec::new();
    if old_cfg.slot_bound != new_cfg.slot_bound {
        diffs.push(World3dFieldDiff {
            field: "slot_bound".into(),
            old_value: old_cfg.slot_bound.to_string(),
            new_value: new_cfg.slot_bound.to_string(),
        });
    }
    if old_cfg.lighthouse_a_height != new_cfg.lighthouse_a_height {
        diffs.push(World3dFieldDiff {
            field: "lighthouse_a_height".into(),
            old_value: old_cfg.lighthouse_a_height.to_string(),
            new_value: new_cfg.lighthouse_a_height.to_string(),
        });
    }
    if old_cfg.lighthouse_b_height != new_cfg.lighthouse_b_height {
        diffs.push(World3dFieldDiff {
            field: "lighthouse_b_height".into(),
            old_value: old_cfg.lighthouse_b_height.to_string(),
            new_value: new_cfg.lighthouse_b_height.to_string(),
        });
    }
    if old_cfg.lighthouse_b_pos != new_cfg.lighthouse_b_pos {
        diffs.push(World3dFieldDiff {
            field: "lighthouse_b_pos".into(),
            old_value: format!("{:?}", old_cfg.lighthouse_b_pos),
            new_value: format!("{:?}", new_cfg.lighthouse_b_pos),
        });
    }
    if old_cfg.sunset_sun.warmth != new_cfg.sunset_sun.warmth {
        diffs.push(World3dFieldDiff {
            field: "sunset_sun_warmth".into(),
            old_value: old_cfg.sunset_sun.warmth.to_string(),
            new_value: new_cfg.sunset_sun.warmth.to_string(),
        });
    }
    if old_cfg.sunset_sun.color_rgb != new_cfg.sunset_sun.color_rgb {
        diffs.push(World3dFieldDiff {
            field: "sunset_sun_color".into(),
            old_value: format!("{:?}", old_cfg.sunset_sun.color_rgb),
            new_value: format!("{:?}", new_cfg.sunset_sun.color_rgb),
        });
    }
    World3dPreviewDiff {
        scope_label: scope_label.into(),
        target_instance,
        field_diffs: diffs,
        affected_files,
        shared_asset_hashes_unchanged,
    }
}

pub fn file_sha256(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}
