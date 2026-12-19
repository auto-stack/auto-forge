use forge_agent::{
    AgentError, CancelToken, Proposal, ProposalFilePatch, ProviderReply, RealHttpProvider,
    ReplayProvider, ReplayStep, TargetScope,
};
use forge_app::world3d::{
    init_dusk_island_project, reopen_world3d_project, World3dAppError, World3dCoordinator,
};
use forge_app::{
    CreationRequest, InteractionMode, ProjectMemoryStore, PrototypeCoordinator, PrototypeKind,
    RecentProjectsStore, TemplateRegistry,
};
use forge_project::{FileEditKind, ForgeProject, PublishFault, SourceKey};
use forge_runtime::world3d::{
    CameraControlInput, UiOverlayRect, World3dError, World3dInstance, World3dOwnerTracker,
    World3dPickOutcome, World3dSession, LIGHTHOUSE_MESH_ASSET_REL,
};
use glam::Vec3;
use std::fs;
use tempfile::TempDir;

fn real_provider() -> RealHttpProvider {
    RealHttpProvider::from_env_or_arkcli()
        .expect("PLAN-007 requires live model provider via env or ~/.arkcli/config.yaml")
}

#[test]
fn v_world_enter() {
    let tmp = TempDir::new().unwrap();
    let provider = real_provider();

    // 1. Start from Game3D prompt-to-prototype home (Plan 005/006 integration)
    let home_dir = tmp.path().join("home3d");
    let mut proto = PrototypeCoordinator::new(TemplateRegistry::with_builtins());
    let cancel = CancelToken::new();
    let req = CreationRequest {
        request_id: "w3d-enter-home".into(),
        kind: PrototypeKind::Game3D,
        prompt_draft: "Dusk Island 3D adventure starter".into(),
        target_root: home_dir.clone(),
        authorized_workspace_root: tmp.path().to_path_buf(),
        template_id: TemplateRegistry::default_id_for(PrototypeKind::Game3D).into(),
    };
    proto.submit_prototype(&req, &provider, &cancel).unwrap();
    let mut recents = RecentProjectsStore::open(tmp.path().join("recents.json")).unwrap();
    let _home_sess = proto
        .accept_prototype("w3d-enter-home", None, &mut recents)
        .unwrap();

    // Verify 3D home slot exists and begins unbound before entering first 3D scene.
    assert!(home_dir.join("src/front/app.at").is_file());

    // Upgrade project starter files to ordinary 3D Dusk Island template (initially unbound slot).
    let scene_dir = tmp.path().join("dusk_island");
    let tracker = World3dOwnerTracker::new();
    let (mut session, mut world) = init_dusk_island_project(&scene_dir, true, &tracker).unwrap();
    assert!(!World3dCoordinator::is_first_scene_bound(&session.project));
    let memory = ProjectMemoryStore::open(&session.project).unwrap();

    // 2. Describe Dusk Island & two lighthouses with live LLM -> preview diff -> accept
    let coord = World3dCoordinator::new();
    let pending = coord
        .propose_first_scene(
            &session,
            &memory,
            &provider,
            "创建一个黄昏海岛场景：包含地面、出生点、夕阳照明，以及两座共享同一灯塔模型的灯塔",
            &tracker,
            &cancel,
        )
        .unwrap();
    assert!(pending
        .diff
        .field_diffs
        .iter()
        .any(|d| d.field == "slot_bound" && d.new_value == "true"));

    world.close();
    let (_rev, mut live_world) = coord
        .accept_pending_edit(&mut session, pending, None, &tracker)
        .unwrap();
    assert!(World3dCoordinator::is_first_scene_bound(&session.project));

    // 3. Move camera from spawn -> verify ground, both shared-mesh lighthouses, and sunset light
    let spawn_eye = live_world.camera.eye;
    let moved_cam = live_world
        .move_camera(
            CameraControlInput {
                movement: Vec3::new(0.2, 0.0, -1.0),
                pointer_locked: true,
                ..CameraControlInput::default()
            },
            0.25,
        )
        .unwrap();
    assert!(
        moved_cam.eye.z < spawn_eye.z,
        "camera moved forward from spawn"
    );

    let lh_a = live_world
        .instances()
        .iter()
        .find(|i| i.instance_name == "lighthouse_a")
        .unwrap();
    let lh_b = live_world
        .instances()
        .iter()
        .find(|i| i.instance_name == "lighthouse_b")
        .unwrap();
    assert_eq!(lh_a.mesh_sha256, lh_b.mesh_sha256);
    assert!(live_world
        .instances()
        .iter()
        .any(|i| i.instance_name == "ground"));
    assert_eq!(live_world.scene.sunset_sun.name, "sunset_sun");

    let pre_reopen_hash = live_world.render_hash();
    live_world.close();
    drop(session);

    // 4. Reopen project -> skips first-scene question and restores matching source & scene
    let (mut reopened_session, mut reopened_world) =
        reopen_world3d_project(&scene_dir, &tracker).unwrap();
    assert!(World3dCoordinator::is_first_scene_bound(
        &reopened_session.project
    ));
    reopened_session.set_mode(InteractionMode::Play);
    let obs = reopened_session
        .live
        .dispatch_event("EnterGame", &[])
        .unwrap();
    assert_eq!(obs.states.get("entry_count").map(String::as_str), Some("1"));
    assert_ne!(pre_reopen_hash, "");
    assert_eq!(reopened_world.scene.lighthouse_a_height, 2);
    assert_eq!(reopened_world.scene.lighthouse_b_height, 2);

    reopened_world.close();
    assert_eq!(tracker.snapshot().active_viewports, 0);
    assert_eq!(tracker.snapshot().active_assets, 0);
}

#[test]
fn v_world_pick() {
    let tmp = TempDir::new().unwrap();
    let scene_dir = tmp.path().join("pick_scene");
    let tracker = World3dOwnerTracker::new();
    let (session, mut world) = init_dusk_island_project(&scene_dir, false, &tracker).unwrap();

    // Place foreground and background aligned cleanly along camera center ray, keeping off-center B too.
    let pid = session.project.revision.project_id.clone();
    {
        let insts = world.instances_mut();
        // Put lighthouse_a in front of lighthouse_b at same X/Z (z=0 vs z=-6) for occlusion test
        let a = insts
            .iter_mut()
            .find(|i| i.instance_name == "lighthouse_a")
            .unwrap();
        a.position = [0.0, 1.0, 0.0];
        let b = insts
            .iter_mut()
            .find(|i| i.instance_name == "lighthouse_b")
            .unwrap();
        b.position = [0.0, 1.0, -6.0];
        let b_mesh_sha = b.mesh_sha256.clone();
        // Add an off-center editable box/tower mapped cleanly to a valid SourceKey
        insts.push(World3dInstance {
            node_id: "lighthouse".into(),
            instance_id: 3,
            instance_name: "lighthouse_b_offcenter".into(),
            mesh_rel_path: LIGHTHOUSE_MESH_ASSET_REL.into(),
            mesh_sha256: b_mesh_sha,
            position: [3.2, 1.0, -4.0],
            scale: [1.0, 2.0, 1.0],
            visible: true,
            editable: true,
            source_key: Some(SourceKey::new(
                &pid,
                "app",
                "App",
                vec![],
                vec!["lighthouse_b_pos".into()],
            )),
        });
    }

    // 1. Occlusion: foreground lighthouse_a wins over background lighthouse_b
    let center_pt = world
        .project_world_to_logical([0.0, 1.0, 0.0])
        .expect("center projected");
    let hit1 = world
        .pick_at_logical_point(center_pt, world.revision_seq, false)
        .unwrap();
    match hit1 {
        World3dPickOutcome::Instance { instance_name, .. } => {
            assert_eq!(instance_name, "lighthouse_a");
        }
        other => panic!("expected foreground lighthouse_a, got {other:?}"),
    }

    // 2. Move foreground aside -> now background lighthouse_b is nearest visible hit!
    world
        .instances_mut()
        .iter_mut()
        .find(|i| i.instance_name == "lighthouse_a")
        .unwrap()
        .position = [-5.0, 1.0, 0.0];
    let hit2 = world
        .pick_at_logical_point(center_pt, world.revision_seq, false)
        .unwrap();
    match hit2 {
        World3dPickOutcome::Instance { instance_name, .. } => {
            assert_eq!(instance_name, "lighthouse_b");
        }
        other => panic!("expected background lighthouse_b, got {other:?}"),
    }

    // 3. Resize viewport (800x600@1.0 -> 1920x1080@1.5) and pick off-center target
    for (size, scale) in [([800, 600], 1.0_f32), ([1920, 1080], 1.5_f32)] {
        world.set_viewport(size, scale);
        let off_pt = world
            .project_world_to_logical([3.2, 1.0, -4.0])
            .expect("off-center projected");
        let hit_off = world
            .pick_at_logical_point(off_pt, world.revision_seq, false)
            .unwrap();
        match hit_off {
            World3dPickOutcome::Instance { instance_name, .. } => {
                assert_eq!(instance_name, "lighthouse_b_offcenter");
            }
            other => panic!("expected off-center hit at {size:?}, got {other:?}"),
        }
    }

    // 4. UI overlay occludes scene picking (zero scene mutation)
    let off_pt = world.project_world_to_logical([3.2, 1.0, -4.0]).unwrap();
    world.set_ui_overlays(vec![UiOverlayRect {
        id: "inspector-panel".into(),
        bounds: [off_pt[0] - 40.0, off_pt[1] - 40.0, 80.0, 80.0],
        visible: true,
    }]);
    let occluded = world
        .pick_at_logical_point(off_pt, world.revision_seq, false)
        .unwrap();
    assert_eq!(
        occluded,
        World3dPickOutcome::UiOccluded {
            overlay_id: "inspector-panel".into()
        }
    );

    // 5. Navigating ignores clicks; stale revision frame rejects cleanly; sky gives read-only message
    world.set_ui_overlays(vec![]);
    assert_eq!(
        world
            .pick_at_logical_point(off_pt, world.revision_seq, true)
            .unwrap(),
        World3dPickOutcome::IgnoredDuringNavigation
    );
    assert!(matches!(
        world.pick_at_logical_point(off_pt, world.revision_seq + 99, false),
        Err(World3dError::StaleFrame { .. })
    ));
    let sky = world
        .pick_at_logical_point([5.0, 5.0], world.revision_seq, false)
        .unwrap();
    assert!(matches!(
        sky,
        World3dPickOutcome::ReadOnlySky { scene_name, .. } if scene_name == "DuskIsland"
    ));

    world.close();
    assert_eq!(tracker.snapshot().active_viewports, 0);
    assert_eq!(tracker.snapshot().active_assets, 0);
}

#[test]
fn v_world_edit() {
    let tmp = TempDir::new().unwrap();
    let provider = real_provider();
    let scene_dir = tmp.path().join("edit_scene");
    let tracker = World3dOwnerTracker::new();
    let (mut session, mut world) = init_dusk_island_project(&scene_dir, false, &tracker).unwrap();
    session.set_mode(InteractionMode::Edit);

    let mesh_sha_before = fs::read(scene_dir.join(LIGHTHOUSE_MESH_ASSET_REL)).unwrap();
    let mesh_hash_before = forge_app::world3d::file_sha256(&mesh_sha_before);

    // 1. Pick lighthouse_b via 3D raycast
    let b_pos = world
        .instances()
        .iter()
        .find(|i| i.instance_name == "lighthouse_b")
        .unwrap()
        .position;
    let b_pt = world.project_world_to_logical(b_pos).unwrap();
    let picked_b = world
        .pick_at_logical_point(b_pt, world.revision_seq, false)
        .unwrap();
    match &picked_b {
        World3dPickOutcome::Instance {
            instance_name,
            mesh_sha256,
            bounds_height,
            ..
        } => {
            assert_eq!(instance_name, "lighthouse_b");
            assert_eq!(mesh_sha256, &mesh_hash_before);
            assert!((bounds_height - 2.0).abs() < 1e-4);
        }
        other => panic!("expected lighthouse_b, got {other:?}"),
    }

    // 2. Live LLM language edit: "把这座灯塔调高一倍" -> height 2 -> 4, sibling A stays 2, mesh unchanged
    let coord = World3dCoordinator::new();
    let cancel = CancelToken::new();
    let pending_height = coord
        .propose_instance_edit(
            &session,
            &picked_b,
            &provider,
            "把这座灯塔调高一倍",
            &tracker,
            &cancel,
        )
        .unwrap();
    assert_eq!(
        pending_height.diff.target_instance.as_deref(),
        Some("lighthouse_b")
    );
    assert!(pending_height
        .diff
        .field_diffs
        .iter()
        .any(|d| d.field == "lighthouse_b_height" && d.old_value == "2" && d.new_value == "4"));
    assert!(!pending_height
        .diff
        .field_diffs
        .iter()
        .any(|d| d.field == "lighthouse_a_height"));
    assert!(pending_height.diff.shared_asset_hashes_unchanged);

    world.close();
    let (_rev, mut world_after_height) = coord
        .accept_pending_edit(&mut session, pending_height, None, &tracker)
        .unwrap();
    assert_eq!(world_after_height.scene.lighthouse_a_height, 2);
    assert_eq!(world_after_height.scene.lighthouse_b_height, 4);
    let inst_b = world_after_height
        .instances()
        .iter()
        .find(|i| i.instance_name == "lighthouse_b")
        .unwrap();
    assert!((inst_b.rendered_bounds_height() - 4.0).abs() < 1e-4);
    let inst_a = world_after_height
        .instances()
        .iter()
        .find(|i| i.instance_name == "lighthouse_a")
        .unwrap();
    assert!((inst_a.rendered_bounds_height() - 2.0).abs() < 1e-4);
    assert_eq!(
        forge_app::world3d::file_sha256(
            &fs::read(scene_dir.join(LIGHTHOUSE_MESH_ASSET_REL)).unwrap()
        ),
        mesh_hash_before
    );

    // 3. Manual position edit of lighthouse_b
    let b_pos2 = inst_b.position;
    let b_pt2 = world_after_height.project_world_to_logical(b_pos2).unwrap();
    let picked_b2 = world_after_height
        .pick_at_logical_point(b_pt2, world_after_height.revision_seq, false)
        .unwrap();
    let pending_pos = coord
        .preview_manual_position_edit(&session, &picked_b2, [5.0, 0.0, -6.0], &tracker)
        .unwrap();
    world_after_height.close();
    let (_rev, mut world_after_pos) = coord
        .accept_pending_edit(&mut session, pending_pos, None, &tracker)
        .unwrap();
    assert_eq!(world_after_pos.scene.lighthouse_b_pos, [5.0, 0.0, -6.0]);

    // 4. Lighting edit ("将夕阳调暖") via live LLM
    let orig_warmth = world_after_pos.scene.sunset_sun.warmth;
    let pending_light = coord
        .propose_lighting_edit(
            &session,
            &provider,
            "将夕阳调暖一些（提高 sunset_sun_warmth 并让 sunset_sun_color 更暖）",
            &tracker,
            &cancel,
        )
        .unwrap();
    world_after_pos.close();
    let (_rev, mut world_after_light) = coord
        .accept_pending_edit(&mut session, pending_light, None, &tracker)
        .unwrap();
    assert_ne!(
        (
            world_after_light.scene.sunset_sun.warmth,
            world_after_light.scene.sunset_sun.color_rgb
        ),
        (orig_warmth, [255, 165, 110])
    );
    let warmed_warmth = world_after_light.scene.sunset_sun.warmth;
    let warmed_rgb = world_after_light.scene.sunset_sun.color_rgb;
    world_after_light.close();
    drop(session);

    // 5. Reopen & verify persistence + step-by-step Undo/Redo (light -> pos -> height)
    let (mut reopened_sess, mut reopened_world) =
        reopen_world3d_project(&scene_dir, &tracker).unwrap();
    assert_eq!(reopened_world.scene.lighthouse_a_height, 2);
    assert_eq!(reopened_world.scene.lighthouse_b_height, 4);
    assert_eq!(reopened_world.scene.lighthouse_b_pos, [5.0, 0.0, -6.0]);
    assert_eq!(reopened_world.scene.sunset_sun.warmth, warmed_warmth);
    assert_eq!(reopened_world.scene.sunset_sun.color_rgb, warmed_rgb);

    reopened_world.close();
    let (_r1, w_undo_light) = coord.undo(&mut reopened_sess, &tracker).unwrap();
    assert_eq!(w_undo_light.scene.sunset_sun.warmth, orig_warmth);
    assert_eq!(w_undo_light.scene.lighthouse_b_pos, [5.0, 0.0, -6.0]);
    drop(w_undo_light);

    let (_r2, w_undo_pos) = coord.undo(&mut reopened_sess, &tracker).unwrap();
    assert_eq!(w_undo_pos.scene.lighthouse_b_pos, [3.0, 0.0, -6.0]);
    assert_eq!(w_undo_pos.scene.lighthouse_b_height, 4);
    drop(w_undo_pos);

    let (_r3, w_undo_height) = coord.undo(&mut reopened_sess, &tracker).unwrap();
    assert_eq!(w_undo_height.scene.lighthouse_b_height, 2);
    assert_eq!(w_undo_height.scene.lighthouse_a_height, 2);
    drop(w_undo_height);

    // Redo height -> position
    let (_r4, w_redo_height) = coord.redo(&mut reopened_sess, &tracker).unwrap();
    assert_eq!(w_redo_height.scene.lighthouse_b_height, 4);
    drop(w_redo_height);

    assert_eq!(tracker.snapshot().active_viewports, 0);
    assert_eq!(tracker.snapshot().active_assets, 0);
}

#[test]
fn lighting_edit_only_authorizes_the_two_scene_model_fields() {
    let tmp = TempDir::new().unwrap();
    fs::write(tmp.path().join("private.at"), "// unrelated source").unwrap();
    let tracker = World3dOwnerTracker::new();
    let (mut session, world) = init_dusk_island_project(tmp.path(), false, &tracker).unwrap();
    session.set_mode(InteractionMode::Edit);
    assert!(session.project.source_files.contains_key("private.at"));
    let mut coord = World3dCoordinator::new();
    coord.max_repair_attempts = 0;
    let propose = |content: String| {
        let provider = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
            move |job_id, ctx, _| {
                let TargetScope::ExplicitCollection {
                    keys,
                    confirmed: true,
                } = &ctx.scope
                else {
                    panic!("expected explicit light fields")
                };
                assert_eq!(keys.len(), 2);
                assert_eq!(ctx.authorized_files.len(), 1);
                assert!(ctx.authorized_files.contains_key("src/front/app.at"));
                Ok(ProviderReply::Proposed(Proposal {
                    job_id: job_id.into(),
                    base_revision: ctx.base_revision.clone(),
                    context_hash: ctx.context_hash.clone(),
                    scope: ctx.scope.clone(),
                    edits: vec![ProposalFilePatch {
                        rel_path: "src/front/app.at".into(),
                        kind: FileEditKind::Modify,
                        new_content: content.clone(),
                    }],
                    assets: vec![],
                    explanation: "Warm the sunset".into(),
                    requested_tools: vec![],
                    requested_grants: vec![],
                }))
            },
        ))]);
        coord.propose_lighting_edit(
            &session,
            &provider,
            "将夕阳调暖",
            &tracker,
            &CancelToken::new(),
        )
    };
    let original = &session.project.source_files["src/front/app.at"];
    let warmer = original
        .replace("255,165,110", "255,140,75")
        .replace("sunset_sun_warmth int = 60", "sunset_sun_warmth int = 100");
    for invalid in [
        warmer.replace("dusk-horizon", "other-sky"),
        warmer.replace("lighthouse_b_height int = 2", "lighthouse_b_height int = 5"),
    ] {
        assert!(matches!(
            propose(invalid),
            Err(World3dAppError::Agent(AgentError::ScopeViolation(_)))
        ));
    }
    let pending = propose(warmer).unwrap();
    assert_eq!(pending.diff.target_instance.as_deref(), Some("sunset_sun"));
    assert_eq!(pending.diff.field_diffs.len(), 2);
    let sun = &pending.candidate_world.scene.sunset_sun;
    assert_eq!(sun.color_rgb, [255, 140, 75]);
    assert_eq!(sun.warmth, 100);
    pending.cancel();
    assert_eq!(world.scene.sunset_sun.warmth, 60);
    assert_eq!(
        fs::read_to_string(tmp.path().join("src/front/app.at")).unwrap(),
        *original
    );
    assert_eq!(tracker.snapshot().active_viewports, 1);
}

#[test]
fn lighting_edit_rejects_invalid_bindings_before_provider_dispatch() {
    let tmp = TempDir::new().unwrap();
    let tracker = World3dOwnerTracker::new();
    let (mut session, _world) = init_dusk_island_project(tmp.path(), false, &tracker).unwrap();
    session.set_mode(InteractionMode::Edit);
    let coord = World3dCoordinator::new();
    let provider = ReplayProvider::new(vec![]);
    let index = session.project.source_index.clone();
    let color = index
        .entries
        .iter()
        .position(|entry| entry.key.member_path == ["model", "sunset_sun_color"])
        .unwrap();
    for invalid in ["missing", "ambiguous", "read-only"] {
        let mut bad = index.clone();
        match invalid {
            "missing" => {
                bad.entries.remove(color);
            }
            "ambiguous" => bad.entries.push(index.entries[color].clone()),
            _ => bad.entries[color].readonly_reason = Some("read-only light".into()),
        }
        session.project.source_index = bad;
        assert!(
            matches!(
                coord.propose_lighting_edit(
                    &session,
                    &provider,
                    "将夕阳调暖",
                    &tracker,
                    &CancelToken::new()
                ),
                Err(World3dAppError::Agent(AgentError::ScopeViolation(_)))
            ),
            "{invalid}"
        );
    }
    assert!(provider.recorded_prompts.lock().unwrap().is_empty());
}

#[test]
fn v_world_fail() {
    let tmp = TempDir::new().unwrap();
    let scene_dir = tmp.path().join("fail_scene");
    let tracker = World3dOwnerTracker::new();
    let (mut session, mut world) = init_dusk_island_project(&scene_dir, false, &tracker).unwrap();
    session.set_mode(InteractionMode::Edit);

    // 1. Reordered/duplicate instance_id and unmapped source_key must be rejected cleanly
    let b_pos = world
        .instances()
        .iter()
        .find(|i| i.instance_name == "lighthouse_b")
        .unwrap()
        .position;
    let b_pt = world.project_world_to_logical(b_pos).unwrap();

    world.instances_mut().push(World3dInstance {
        node_id: "lighthouse".into(),
        instance_id: 2, // duplicate id
        instance_name: "stale_duplicate".into(),
        mesh_rel_path: LIGHTHOUSE_MESH_ASSET_REL.into(),
        mesh_sha256: "deadbeef".into(),
        position: [10.0, 1.0, -6.0],
        scale: [1.0, 2.0, 1.0],
        visible: true,
        editable: true,
        source_key: None,
    });
    assert!(matches!(
        world.pick_at_logical_point(b_pt, world.revision_seq, false),
        Err(World3dError::UnmappedOrAmbiguousInstance { .. })
    ));

    // Remove duplicate, add unmapped foreground object without SourceKey
    world.instances_mut().pop();
    world.instances_mut().push(World3dInstance {
        node_id: "prop".into(),
        instance_id: 99,
        instance_name: "unmapped_prop".into(),
        mesh_rel_path: LIGHTHOUSE_MESH_ASSET_REL.into(),
        mesh_sha256: "none".into(),
        position: [b_pos[0], b_pos[1], b_pos[2] + 1.5],
        scale: [1.0, 2.0, 1.0],
        visible: true,
        editable: false,
        source_key: None,
    });
    assert!(matches!(
        world.pick_at_logical_point(b_pt, world.revision_seq, false),
        Err(World3dError::UnmappedOrAmbiguousInstance { .. })
    ));
    world.instances_mut().pop();

    // 2. Corrupt/missing mesh asset fails safely without leaking owners or breaking existing scene
    let mut bad_assets = session.project.asset_files.clone();
    bad_assets.insert(LIGHTHOUSE_MESH_ASSET_REL.into(), b"{ bad json !!!".to_vec());
    let bad_open = World3dSession::open(
        &session.project.revision.project_id,
        session.project.revision.seq,
        &session.project.source_files,
        &bad_assets,
        &session.project.source_index,
        &tracker,
    );
    assert!(matches!(bad_open, Err(World3dError::InvalidAsset(..))));
    assert_eq!(tracker.snapshot().active_viewports, 1);
    assert_eq!(tracker.snapshot().active_assets, 1);

    // 3. Cancelled proposal & simulated publish fault leave original scene and sibling intact
    let picked_b = world
        .pick_at_logical_point(b_pt, world.revision_seq, false)
        .unwrap();
    let coord = World3dCoordinator::new();
    let cancel_tok = CancelToken::new();
    cancel_tok.cancel();
    let cancelled_replay =
        ReplayProvider::new(vec![ReplayStep::Reply(Box::new(ProviderReply::Cancelled))]);
    assert!(matches!(
        coord.propose_instance_edit(
            &session,
            &picked_b,
            &cancelled_replay,
            "double height",
            &tracker,
            &cancel_tok,
        ),
        Err(World3dAppError::Cancelled(_))
    ));

    let pending_fault = coord
        .preview_manual_position_edit(&session, &picked_b, [6.0, 0.0, -6.0], &tracker)
        .unwrap();
    let res_fault = coord.accept_pending_edit(
        &mut session,
        pending_fault,
        Some(PublishFault::FailAtFile(0)),
        &tracker,
    );
    assert!(res_fault.is_err());

    // Original scene & sibling remain untouched and pickable!
    assert_eq!(world.scene.lighthouse_a_height, 2);
    assert_eq!(world.scene.lighthouse_b_height, 2);
    assert_eq!(world.scene.lighthouse_b_pos, [3.0, 0.0, -6.0]);
    assert!(matches!(
        world.pick_at_logical_point(b_pt, world.revision_seq, false),
        Ok(World3dPickOutcome::Instance { instance_name, .. }) if instance_name == "lighthouse_b"
    ));

    // Close window cleanly releases all viewport and mesh owners
    world.close();
    assert_eq!(tracker.snapshot().active_viewports, 0);
    assert_eq!(tracker.snapshot().active_assets, 0);

    // Reopen with journal recovery and verify normal project still works after recovery
    drop(session);
    ForgeProject::recover(&scene_dir).unwrap();
    let (proj_rec, mut w_rec) = reopen_world3d_project(&scene_dir, &tracker).unwrap();
    assert_eq!(w_rec.scene.lighthouse_a_height, 2);
    assert_eq!(w_rec.scene.lighthouse_b_height, 2);
    let b_pt_rec = w_rec.project_world_to_logical(b_pos).unwrap();
    assert!(matches!(
        w_rec.pick_at_logical_point(b_pt_rec, w_rec.revision_seq, false),
        Ok(World3dPickOutcome::Instance { instance_name, .. }) if instance_name == "lighthouse_b"
    ));
    w_rec.close();
    drop(proj_rec);
    assert_eq!(tracker.snapshot().active_viewports, 0);
    assert_eq!(tracker.snapshot().active_assets, 0);
}
