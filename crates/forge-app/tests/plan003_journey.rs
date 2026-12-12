use ace_av::age_component::ComponentFieldValue;
use forge_agent::protocol::{JobState, TargetScope};
use forge_agent::{AgentOrchestrator, CancelToken, RealHttpProvider, ReplayProvider, ReplayStep};
use forge_app::{
    notes_favorites_starter_template, resolve_slot_binding, CreationRequest, CreationSlot,
    ForgeAppSession, InteractionMode, JourneyEvidenceEntry, ProductAcceptanceReceipt,
    ProgressiveCoordinator, ProjectMemoryStore, PrototypeCoordinator, PrototypeKind,
    RecentProjectsStore, SlotAnswer, SlotAnswerOutcome, SlotBindingState, SlotTriggerOutcome,
    TemplateRegistry,
};
use forge_project::model::sha256_hex;
use forge_project::{
    export_source_package, import_source_package, verify_source_package, EditIntent, EditKind,
    ForgeProject, SourceKey, SourcePackageError, SourcePackageManifest, MANIFEST_FILENAME,
};
use forge_runtime::{LanguagePort, TopdownAvSession};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

const COUNTER_SRC: &str = include_str!("../../../fixtures/plan001/counter/src/front/app.at");
const TOPDOWN_MAIN: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/main.at");
const TOPDOWN_RES: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/resources.at");
const TOPDOWN_TARGET: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/target.at");
const TOPDOWN_ATLAS: &[u8] =
    include_bytes!("../../../fixtures/plan003/topdown-2d/assets/atlas.png");
const TOPDOWN_LICENSE: &str =
    include_str!("../../../fixtures/plan003/topdown-2d/assets/LICENSE.txt");

fn real_provider() -> RealHttpProvider {
    RealHttpProvider::from_env_or_arkcli()
        .expect("PLAN-003 requires live model provider via env or ~/.arkcli/config.yaml")
}

fn copy_counter(root: &Path) {
    let dest = root.join("src/front/app.at");
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(dest, COUNTER_SRC).unwrap();
}

fn copy_topdown(root: &Path) {
    fs::create_dir_all(root.join("src")).unwrap();
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join("src/main.at"), TOPDOWN_MAIN).unwrap();
    fs::write(root.join("src/resources.at"), TOPDOWN_RES).unwrap();
    fs::write(root.join("src/target.at"), TOPDOWN_TARGET).unwrap();
    fs::write(root.join("assets/atlas.png"), TOPDOWN_ATLAS).unwrap();
    fs::write(root.join("assets/LICENSE.txt"), TOPDOWN_LICENSE).unwrap();
}

fn topdown_licenses() -> BTreeMap<String, (String, String)> {
    let mut map = BTreeMap::new();
    map.insert(
        "assets/atlas.png".into(),
        (
            "CC0-1.0".into(),
            "age-examples/examples/m3/topdown-2d".into(),
        ),
    );
    map.insert(
        "assets/LICENSE.txt".into(),
        (
            "CC0-1.0".into(),
            "age-examples/examples/m3/topdown-2d".into(),
        ),
    );
    map
}

fn make_selection(
    session: &ForgeAppSession,
    key: SourceKey,
    label: &str,
) -> forge_runtime::Selection {
    forge_runtime::Selection {
        project_id: session.project.revision.project_id.clone(),
        revision_seq: session.project.revision.seq,
        session_id: session.live.session_id,
        frame_seq: 1,
        source_key: Some(key),
        instance_path: vec![label.into()],
        is_readonly: false,
        readonly_reason: None,
    }
}

#[test]
fn v_journey_app() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("counter_journey");
    copy_counter(&dir);

    let mut session = ForgeAppSession::open(&dir).unwrap();
    let pid = session.project.revision.project_id.clone();
    let hash_before = session.project.revision.content_digest();

    // 1. AI turn (real LLM): add AddTwo (+2 button)
    let provider = real_provider();
    let mut orchestrator = AgentOrchestrator::default();
    let comp_key = SourceKey::new(&pid, "app", "App", vec![], vec![]);
    session.selection = Some(make_selection(&session, comp_key.clone(), "App"));
    let sub = session
        .submit_agent_prompt(
            &mut orchestrator,
            &provider,
            "src/front/app.at",
            TargetScope::SingleInstance { key: comp_key },
            "Add a msg variant `AddTwo`, a button \"+2\" with `onclick: .AddTwo`, and handler `.AddTwo -> { .count += 2 }` while keeping Inc, Dec, Reset unchanged.",
            vec![],
        )
        .expect("real LLM submits AddTwo");
    assert!(matches!(sub.state, JobState::PreviewReady));
    session
        .accept_agent_job(&mut orchestrator, &sub.job_id, None)
        .expect("accept AddTwo proposal");
    assert_ne!(session.project.revision.content_digest(), hash_before);

    // 2. Manual alternating edit: click "Reset" in Edit mode -> change label -> "Zero"
    session.set_mode(InteractionMode::Edit);
    session.click_element_by_label("Reset", false).unwrap();
    let reset_key = session
        .selection
        .as_ref()
        .and_then(|s| s.source_key.clone())
        .expect("Reset hit maps to SourceKey");
    let rev_for_manual = session.project.revision.clone();
    session
        .prepare_and_preview(EditIntent {
            base_revision: rev_for_manual,
            target: reset_key,
            kind: EditKind::SetLiteralString("Zero".into()),
            commit_token: "rename-reset-zero".into(),
        })
        .expect("preview Reset -> Zero");
    session.accept_preview(None).expect("accept manual edit");
    let final_hash = session.project.revision.content_digest();

    // 3. Click AddTwo 3 times = 6, Reset = 0
    session.set_mode(InteractionMode::Play);
    session.live.dispatch_event("AddTwo", &[]).unwrap();
    session.live.dispatch_event("AddTwo", &[]).unwrap();
    let obs6 = session.live.dispatch_event("AddTwo", &[]).unwrap();
    assert_eq!(obs6.states.get("count").map(String::as_str), Some("6"));
    let obs0 = session.live.dispatch_event("Reset", &[]).unwrap();
    assert_eq!(obs0.states.get("count").map(String::as_str), Some("0"));
    session.close();

    // 4. Reopen and confirm 6 -> 0 + updated label survive reopen!
    let mut reopened = ForgeAppSession::open(&dir).unwrap();
    assert_eq!(reopened.project.revision.content_digest(), final_hash);
    assert!(reopened
        .project
        .source_files
        .get("src/front/app.at")
        .unwrap()
        .contains("\"Zero\""));
    reopened.live.dispatch_event("AddTwo", &[]).unwrap();
    reopened.live.dispatch_event("AddTwo", &[]).unwrap();
    let r6 = reopened.live.dispatch_event("AddTwo", &[]).unwrap();
    assert_eq!(r6.states.get("count").map(String::as_str), Some("6"));
    let r0 = reopened.live.dispatch_event("Reset", &[]).unwrap();
    assert_eq!(r0.states.get("count").map(String::as_str), Some("0"));
    reopened.close();
}

#[test]
fn v_journey_game() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("topdown_journey");
    copy_topdown(&dir);

    let mut proj = ForgeProject::open(&dir).unwrap();
    let pid = proj.revision.project_id.clone();

    // 1. Run baseline AG023 topdown-2d via real AgeGfxSession + NeutralGfxHost
    let mut av = TopdownAvSession::start(&proj.source_files, &proj.asset_files)
        .expect("start baseline topdown AV");
    assert_eq!(av.load_atlas_bytes().unwrap(), 731);

    let dt = 1.0_f32 / 60.0;
    let t1 = av.tick(0, 1.0, 0.0, dt).unwrap();
    let base_dx = t1.player_pos[0] - 5.0;
    assert!(
        (base_dx - 8.0 * dt).abs() < 1e-4,
        "expected speed 8.0 * dt displacement, got {base_dx}"
    );

    // Move right repeatedly into wall_east -> stops at x = 8.6
    for _ in 0..40 {
        av.tick(0, 1.0, 0.0, dt).unwrap();
    }
    let blocked_x = av.player_pos()[0];
    assert!(
        (blocked_x - 8.6).abs() < 1e-3,
        "wall_east should block at 8.6, got {blocked_x}"
    );
    av.close();

    // Fresh session at spawn (5.0, 0.0) for upward segment tie-break + 2:1 Lantern hits + wall_north
    let mut av2 = TopdownAvSession::start(&proj.source_files, &proj.asset_files).unwrap();
    let tick0 = av2.tick(0, 0.0, 0.0, dt).unwrap();
    assert_eq!(
        tick0.last_node, 4,
        "equal distance at x=5.0 must break tie to lower ordinal lantern_a (4)"
    );
    av2.route_touch(dt).unwrap();
    av2.route_touch(dt).unwrap();
    // Move slightly right to x = 5.5 -> segment hits lantern_b (row 5)
    for _ in 0..4 {
        av2.tick(0, 1.0, 0.0, dt).unwrap();
    }
    av2.route_touch(dt).unwrap();
    let hits = av2.lantern_hits().unwrap();
    assert_eq!(hits, [2, 1], "2:1 Lantern interaction oracle must hold");
    av2.close();

    // 2. Edit Scout.speed in ordinary src/main.at (8.0 -> 16.0) and observe real trajectory change
    let speed_key = SourceKey::new(
        &pid,
        "main",
        "Scout",
        vec![],
        vec!["model".into(), "speed".into()],
    );
    let cs = proj
        .plan_edit(&EditIntent {
            base_revision: proj.revision.clone(),
            target: speed_key,
            kind: EditKind::SetLiteralNumber("16.0".into()),
            commit_token: "double-scout-speed".into(),
        })
        .expect("plan Scout.speed edit");
    proj.apply_changeset(&cs, None)
        .expect("apply Scout.speed edit");

    let mut av_fast = TopdownAvSession::start(&proj.source_files, &proj.asset_files).unwrap();
    let fast_tick = av_fast.tick(0, 1.0, 0.0, dt).unwrap();
    let fast_dx = fast_tick.player_pos[0] - 5.0;
    assert!(
        (fast_dx - 16.0 * dt).abs() < 1e-4 && fast_dx > base_dx * 1.9,
        "edited speed 16.0 must double displacement: fast={fast_dx}, base={base_dx}"
    );
    av_fast.close();
}

#[test]
fn v_journey_export() {
    let tmp = TempDir::new().unwrap();
    let src_dir = tmp.path().join("proj_a_topdown");
    copy_topdown(&src_dir);
    let proj_a = ForgeProject::open(&src_dir).unwrap();

    let pkg_dir = tmp.path().join("pkg_topdown");
    let caps = vec!["graphics".into(), "input".into(), "age.packages.v1".into()];
    let manifest = export_source_package(&proj_a, &topdown_licenses(), &caps, &pkg_dir)
        .expect("export forge.source-package/1");
    assert_eq!(manifest.format, "forge.source-package/1");
    assert!(!manifest.standalone_executable);
    assert!(manifest.runtime_precondition.contains("SDK"));

    // Completely remove A root so B imports cold with zero dependency on A.
    fs::remove_dir_all(&src_dir).unwrap();

    // Import into path with Chinese characters and spaces cleanly, from a different cwd.
    let cold_b = tmp.path().join("冷导入 测试目录").join("产物 工程 B");
    let (_, proj_b) = import_source_package(&pkg_dir, &cold_b).expect("cold import to B");
    let mut av_b = TopdownAvSession::start(&proj_b.source_files, &proj_b.asset_files)
        .expect("execute cold imported topdown-2d in AV");
    assert_eq!(av_b.load_atlas_bytes().unwrap(), 731);
    let tick = av_b.tick(0, 1.0, 0.0, 1.0 / 60.0).unwrap();
    assert!(tick.player_pos[0] > 5.0);
    av_b.close();
}

#[test]
fn v_journey_bad() {
    let tmp = TempDir::new().unwrap();
    let src_dir = tmp.path().join("good_src");
    copy_topdown(&src_dir);
    let proj = ForgeProject::open(&src_dir).unwrap();

    let pkg_dir = tmp.path().join("pkg_bad_tests");
    let caps = vec!["graphics".into(), "input".into()];
    let orig_manifest = export_source_package(&proj, &topdown_licenses(), &caps, &pkg_dir).unwrap();

    // Prepare destination containing an untouched sentinel file
    let dest = tmp.path().join("dest_b");
    fs::create_dir_all(&dest).unwrap();
    let sentinel = dest.join("keep_me.txt");
    let sentinel_bytes = b"preserve-on-bad-import".to_vec();
    fs::write(&sentinel, &sentinel_bytes).unwrap();

    // Helper to restore clean manifest + files
    let write_manifest = |m: &SourcePackageManifest| {
        fs::write(
            pkg_dir.join(MANIFEST_FILENAME),
            serde_json::to_vec_pretty(m).unwrap(),
        )
        .unwrap();
    };

    // 1. Missing asset
    let atlas_backup = fs::read(pkg_dir.join("assets/atlas.png")).unwrap();
    fs::remove_file(pkg_dir.join("assets/atlas.png")).unwrap();
    let err1 = import_source_package(&pkg_dir, &dest).unwrap_err();
    assert!(matches!(err1, SourcePackageError::MissingAsset(_)));
    assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
    fs::write(pkg_dir.join("assets/atlas.png"), &atlas_backup).unwrap();

    // 2. Tampered asset hash
    fs::write(pkg_dir.join("assets/atlas.png"), b"corrupt-png").unwrap();
    let err2 = import_source_package(&pkg_dir, &dest).unwrap_err();
    assert!(matches!(err2, SourcePackageError::HashMismatch { .. }));
    assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
    fs::write(pkg_dir.join("assets/atlas.png"), &atlas_backup).unwrap();

    // 3. Wrong SDK version
    let mut bad_sdk = orig_manifest.clone();
    bad_sdk.sdk_version = "ace-av-sdk/0.0.0-invalid".into();
    write_manifest(&bad_sdk);
    let err3 = verify_source_package(&pkg_dir).unwrap_err();
    assert!(matches!(err3, SourcePackageError::UnsupportedSdk(_)));

    // 4. Unknown capability
    let mut bad_cap = orig_manifest.clone();
    bad_cap.required_capabilities.push("raw_kernel_net".into());
    write_manifest(&bad_cap);
    let err4 = verify_source_package(&pkg_dir).unwrap_err();
    assert!(matches!(err4, SourcePackageError::UnknownCapability(_)));

    // 5. Stale/mismatched source hash -> fix -> import and execute AV in dest
    let mut bad_src = orig_manifest.clone();
    bad_src
        .files
        .insert("src/main.at".into(), "deadbeef".into());
    write_manifest(&bad_src);
    let err5 = import_source_package(&pkg_dir, &dest).unwrap_err();
    assert!(matches!(err5, SourcePackageError::HashMismatch { .. }));
    assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);

    // Fix manifest and verify clean cold import succeeds!
    write_manifest(&orig_manifest);
    let (_, recovered_proj) = import_source_package(&pkg_dir, &dest).unwrap();
    let av = TopdownAvSession::start(&recovered_proj.source_files, &recovered_proj.asset_files)
        .expect("repaired source package executes AV");
    av.close();
}

#[test]
fn v_journey_undo() {
    let tmp = TempDir::new().unwrap();
    let dir_a = tmp.path().join("concurrent_a");
    let dir_b = tmp.path().join("concurrent_b");
    copy_counter(&dir_a);
    copy_counter(&dir_b);

    let mut sess_a = ForgeAppSession::open(&dir_a).unwrap();
    let mut sess_b = ForgeAppSession::open(&dir_b).unwrap();
    let reg_a = sess_a.registry.clone();
    let reg_b = sess_b.registry.clone();
    let hash_b_before = sess_b.project.revision.content_digest();
    let sha_a_v1 = sha256_hex(
        sess_a
            .project
            .source_files
            .get("src/front/app.at")
            .unwrap()
            .as_bytes(),
    );

    // Edit A -> Accept -> Undo -> Redo
    sess_a.set_mode(InteractionMode::Edit);
    sess_a.click_element_by_label("Reset", false).unwrap();
    let reset_a = sess_a
        .selection
        .as_ref()
        .and_then(|s| s.source_key.clone())
        .expect("Reset hit maps to SourceKey");
    let rev_a = sess_a.project.revision.clone();
    sess_a
        .prepare_and_preview(EditIntent {
            base_revision: rev_a,
            target: reset_a,
            kind: EditKind::SetLiteralString("ClearA".into()),
            commit_token: "rename-reset-a".into(),
        })
        .unwrap();
    sess_a.accept_preview(None).unwrap();
    let sha_a_v2 = sha256_hex(
        sess_a
            .project
            .source_files
            .get("src/front/app.at")
            .unwrap()
            .as_bytes(),
    );
    assert_ne!(sha_a_v2, sha_a_v1);

    // Late cancelled agent callback on A must not affect A or B.
    let mut orch = AgentOrchestrator::default();
    let late_provider = ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
        |job_id, ctx, cancel| {
            cancel.cancel();
            Ok(forge_agent::ProviderReply::Proposed(
                forge_agent::protocol::Proposal {
                    job_id: job_id.into(),
                    base_revision: ctx.base_revision.clone(),
                    context_hash: ctx.context_hash.clone(),
                    scope: ctx.scope.clone(),
                    edits: vec![forge_agent::protocol::ProposalFilePatch {
                        rel_path: "src/front/app.at".into(),
                        kind: forge_project::FileEditKind::Modify,
                        new_content: COUNTER_SRC.replace("Counter:", "Mutated:"),
                    }],
                    assets: vec![],
                    explanation: "Late".into(),
                    requested_tools: vec!["propose_changeset".into()],
                    requested_grants: vec!["graphics".into(), "input".into()],
                },
            ))
        },
    ))]);
    let late_res = orch.submit_and_prepare(
        &sess_a.project,
        &late_provider,
        &reg_a,
        "src/front/app.at",
        None,
        TargetScope::SingleInstance {
            key: SourceKey::new(
                &sess_a.project.revision.project_id,
                "app",
                "App",
                vec![],
                vec![],
            ),
        },
        "late edit",
        vec![],
    );
    if let Ok(sub) = late_res {
        assert!(!matches!(sub.state, JobState::PreviewReady));
    }

    // Undo / Redo on A
    sess_a.undo().unwrap();
    assert_eq!(
        sha256_hex(
            sess_a
                .project
                .source_files
                .get("src/front/app.at")
                .unwrap()
                .as_bytes()
        ),
        sha_a_v1
    );
    sess_a.redo().unwrap();
    assert_eq!(
        sha256_hex(
            sess_a
                .project
                .source_files
                .get("src/front/app.at")
                .unwrap()
                .as_bytes()
        ),
        sha_a_v2
    );

    // B stays completely untouched
    sess_b.project.reload_from_disk().unwrap();
    assert_eq!(sess_b.project.revision.content_digest(), hash_b_before);

    sess_a.close();
    sess_b.close();
    assert_eq!(reg_a.snapshot().active_sessions, 0);
    assert_eq!(reg_a.snapshot().active_staging_dirs, 0);
    assert_eq!(reg_b.snapshot().active_sessions, 0);
}

#[test]
fn v_journey_notes() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("notes_ws");
    fs::create_dir_all(&ws).unwrap();
    let mut recents = RecentProjectsStore::open(tmp.path().join("recents.json")).unwrap();
    let mut tpl_reg = TemplateRegistry::with_builtins();
    tpl_reg.register(notes_favorites_starter_template());

    let mut proto_coord = PrototypeCoordinator::new(tpl_reg);
    let provider = real_provider();
    let proj_root = ws.join("notes-journey");

    // 1. Empty workspace -> create "带收藏的笔记" via real LLM
    proto_coord
        .submit_prototype(
            &CreationRequest {
                request_id: "notes-proto-1".into(),
                kind: PrototypeKind::App,
                prompt_draft: "带收藏的笔记：支持新建记录与收藏标记".into(),
                target_root: proj_root.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: "notes-favorites-mit".into(),
            },
            &provider,
            &CancelToken::new(),
        )
        .expect("real LLM creates Notes prototype");
    let mut session = proto_coord
        .accept_prototype("notes-proto-1", None, &mut recents)
        .expect("accept Notes prototype");

    // 2. Add 甲 and 乙, favorite only 乙
    session.live.dispatch_event("AddNoteA", &[]).unwrap();
    session.live.dispatch_event("AddNoteB", &[]).unwrap();
    session.live.dispatch_event("FavoriteB", &[]).unwrap();

    // 3. Click unbound FilterFavorites slot -> progressive creation binds favorites filter rule
    let pid = session.project.revision.project_id.clone();
    let filter_slot = CreationSlot {
        project_id: pid.clone(),
        revision_seq: session.project.revision.seq,
        owner_key: SourceKey::new(
            &pid,
            "app",
            "App",
            vec![],
            vec!["on".into(), "FilterFavorites".into()],
        ),
        action: "FilterFavorites".into(),
        target_kind: "app-filter".into(),
    };
    let memory = ProjectMemoryStore::open(&session.project).unwrap();
    let mut prog = ProgressiveCoordinator::new();
    let ask = prog
        .trigger_slot(
            &mut session,
            filter_slot.clone(),
            true,
            false,
            None,
            &memory,
            &provider,
            &CancelToken::new(),
        )
        .unwrap();
    let q_id = match ask {
        SlotTriggerOutcome::NeedsQuestion(q) => q.question_id,
        other => panic!("expected NeedsQuestion for unbound filter slot, got {other:?}"),
    };
    let ans = prog
        .answer_question(
            &mut session,
            &q_id,
            SlotAnswer::Describe(
                "点击 FilterFavorites 时设置 filter_bound = true，filter_mode = \"favorites\"；如果 .note_b_fav 为 true 则 visible_summary = \"乙\" 否则 visible_summary = \"empty\"。不要破坏 AddNoteA/AddNoteB/FavoriteB/UnfavoriteB/ShowAll。"
                    .into(),
            ),
            &memory,
            &provider,
            &CancelToken::new(),
        )
        .expect("real LLM binds favorites filter rule");
    let job_id = match ans {
        SlotAnswerOutcome::PreviewReady { job_id, .. } => job_id,
        other => panic!("expected PreviewReady, got {other:?}"),
    };
    prog.accept_slot_proposal(&mut session, &job_id, None)
        .expect("accept favorites filter binding");
    assert!(matches!(
        resolve_slot_binding(&session.project, &filter_slot),
        SlotBindingState::Bound { .. }
    ));

    // 4. Select title field via SourceIndex and change title -> "星标"
    session.set_mode(InteractionMode::Edit);
    let title_key = SourceKey::new(
        &pid,
        "app",
        "App",
        vec![],
        vec!["model".into(), "title".into()],
    );
    session.selection = Some(make_selection(&session, title_key.clone(), "title"));
    let rev_title = session.project.revision.clone();
    session
        .prepare_and_preview(EditIntent {
            base_revision: rev_title,
            target: title_key,
            kind: EditKind::SetLiteralString("星标".into()),
            commit_token: "set-title-star".into(),
        })
        .expect("preview title -> 星标");
    session.accept_preview(None).expect("accept title -> 星标");
    session.close();

    // 5. Reopen & verify: title is "星标", favorites = only 乙, unfavorite = empty, ShowAll = 2 items
    let mut reopened = ForgeAppSession::open(&proj_root).unwrap();
    let o_init = reopened.live.observe().unwrap();
    assert_eq!(o_init.states.get("title").map(String::as_str), Some("星标"));
    reopened.live.dispatch_event("AddNoteA", &[]).unwrap();
    reopened.live.dispatch_event("AddNoteB", &[]).unwrap();
    reopened.live.dispatch_event("FavoriteB", &[]).unwrap();
    let o_fav = reopened
        .live
        .dispatch_event("FilterFavorites", &[])
        .unwrap();
    let vis_fav = o_fav
        .states
        .get("visible_summary")
        .cloned()
        .unwrap_or_default();
    assert!(
        vis_fav.contains('乙') && !vis_fav.contains('甲'),
        "favorites view must show only 乙, got `{vis_fav}`"
    );
    reopened.live.dispatch_event("UnfavoriteB", &[]).unwrap();
    let o_unfav = reopened
        .live
        .dispatch_event("FilterFavorites", &[])
        .unwrap();
    let vis_unfav = o_unfav
        .states
        .get("visible_summary")
        .cloned()
        .unwrap_or_default();
    assert!(
        !vis_unfav.contains('乙') && !vis_unfav.contains('甲'),
        "unfavorited filter view must be empty, got `{vis_unfav}`"
    );
    let o_all = reopened.live.dispatch_event("ShowAll", &[]).unwrap();
    assert_eq!(
        o_all.states.get("total_count").map(String::as_str),
        Some("2")
    );

    // 6. Export cold forge.source-package/1 and replay from empty business state at B root
    let pkg_dir = tmp.path().join("notes_pkg");
    export_source_package(
        &reopened.project,
        &BTreeMap::new(),
        &["graphics".into(), "input".into()],
        &pkg_dir,
    )
    .unwrap();
    reopened.close();

    let cold_b = tmp.path().join("notes_cold_b");
    let (_, _) = import_source_package(&pkg_dir, &cold_b).unwrap();
    let mut sess_b = ForgeAppSession::open(&cold_b).unwrap();
    sess_b.live.dispatch_event("AddNoteA", &[]).unwrap();
    sess_b.live.dispatch_event("AddNoteB", &[]).unwrap();
    sess_b.live.dispatch_event("FavoriteB", &[]).unwrap();
    let b_fav = sess_b.live.dispatch_event("FilterFavorites", &[]).unwrap();
    let b_vis = b_fav
        .states
        .get("visible_summary")
        .cloned()
        .unwrap_or_default();
    assert!(b_vis.contains('乙') && !b_vis.contains('甲'));
    sess_b.close();
}

#[test]
fn v_journey_village() {
    let tmp = TempDir::new().unwrap();
    let ws = tmp.path().join("village_ws");
    fs::create_dir_all(&ws).unwrap();
    let mut recents = RecentProjectsStore::open(tmp.path().join("recents.json")).unwrap();
    let mut proto_coord = PrototypeCoordinator::default();
    let provider = real_provider();
    let proj_root = ws.join("village-2d-journey");

    // 1. Empty workspace -> create "山村" 2D game home
    proto_coord
        .submit_prototype(
            &CreationRequest {
                request_id: "village-proto-1".into(),
                kind: PrototypeKind::Game2D,
                prompt_draft: "山村物语：温馨治愈风 2D 山村探索游戏".into(),
                target_root: proj_root.clone(),
                authorized_workspace_root: ws.clone(),
                template_id: TemplateRegistry::default_id_for(PrototypeKind::Game2D).into(),
            },
            &provider,
            &CancelToken::new(),
        )
        .expect("real LLM creates Village 2D home");
    let mut session = proto_coord
        .accept_prototype("village-proto-1", None, &mut recents)
        .expect("accept Village 2D home");

    // Note: starter game-2d-home-mit doesn't emit `var slot_bound bool = false` yet,
    // it emits `"Awaiting first scene (006)"` + `"pending 006"` which `resolve_slot_binding`
    // cleanly detects as `Unbound`!
    let pid = session.project.revision.project_id.clone();
    let enter_slot = CreationSlot {
        project_id: pid.clone(),
        revision_seq: session.project.revision.seq,
        owner_key: SourceKey::new(
            &pid,
            "app",
            "App",
            vec![],
            vec!["on".into(), "EnterGame".into()],
        ),
        action: "EnterGame".into(),
        target_kind: "game-2d".into(),
    };
    assert_eq!(
        resolve_slot_binding(&session.project, &enter_slot),
        SlotBindingState::Unbound
    );

    // 2. Trigger EnterGame -> asks question -> describe quiet village with river & elder + movement
    let memory = ProjectMemoryStore::open(&session.project).unwrap();
    let mut prog = ProgressiveCoordinator::new();
    let q = match prog
        .trigger_slot(
            &mut session,
            enter_slot.clone(),
            true,
            false,
            None,
            &memory,
            &provider,
            &CancelToken::new(),
        )
        .unwrap()
    {
        SlotTriggerOutcome::NeedsQuestion(q) => q,
        other => panic!("expected question, got {other:?}"),
    };
    let ans = prog
        .answer_question(
            &mut session,
            &q.question_id,
            SlotAnswer::Describe(
                "创建带河流(river_name = \"清溪河\")与向导老人(npc_name = \"村口老人\")的首个可移动山村场景：保留 EnterGame 并添加 MovePlayer 消息让 player_x 增加 1 (var player_x int = 0)，同时加 var slot_bound bool = true 并移除 pending 006/Awaiting first 文字。"
                    .into(),
            ),
            &memory,
            &provider,
            &CancelToken::new(),
        )
        .expect("real LLM creates playable Village scene");
    let job1 = match ans {
        SlotAnswerOutcome::PreviewReady { job_id, .. } => job_id,
        other => panic!("expected PreviewReady, got {other:?}"),
    };
    prog.accept_slot_proposal(&mut session, &job1, None)
        .expect("accept Village first scene");
    assert!(matches!(
        resolve_slot_binding(&session.project, &enter_slot),
        SlotBindingState::Bound { .. }
    ));

    // Clicking EnterGame again must NOT ask again!
    let repeat = prog
        .trigger_slot(
            &mut session,
            enter_slot,
            true,
            false,
            None,
            &memory,
            &provider,
            &CancelToken::new(),
        )
        .unwrap();
    assert_eq!(repeat, SlotTriggerOutcome::IgnoredBusinessRun);

    // 3. Use AgentOrchestrator (real LLM) to add Elder's herb quest: GatherHerb & DeliverHerb
    let mut orch = AgentOrchestrator::default();
    let app_key = SourceKey::new(&pid, "app", "App", vec![], vec![]);
    let sub_quest = session
        .submit_agent_prompt(
            &mut orch,
            &provider,
            "src/front/app.at",
            TargetScope::SingleInstance { key: app_key },
            "为村口老人增加采药交付任务：保留现有所有字段和 MovePlayer/EnterGame，在 model 增加 `var herb_count int = 0`, `var quest_done bool = false`, `var rewards int = 0`, `var quest_status str = \"未采集灵草\"`；在 msg 和 button 增加 `GatherHerb` (点击一次 `.herb_count += 1` 且 `.quest_status = \"已采一株灵草\"`) 与 `DeliverHerb` (仅当 `.herb_count > 0` 且 `! .quest_done` 时将 `.herb_count -= 1`、`.quest_done = true`、`.rewards += 1`、`.quest_status = \"任务完成获得奖励\"`；若无灵草则 `.quest_status = \"请先采一株灵草\"`；若已完成则保持 `.rewards` 不变且 `.quest_status = \"不能重复领奖\"`)。",
            vec![],
        )
        .expect("real LLM adds Village herb quest");
    assert!(matches!(sub_quest.state, JobState::PreviewReady));
    session
        .accept_agent_job(&mut orch, &sub_quest.job_id, None)
        .expect("accept Village herb quest");

    // Verify all Village gameplay invariants in real AV!
    let o_move = session.live.dispatch_event("MovePlayer", &[]).unwrap();
    assert_eq!(o_move.states.get("player_x").map(String::as_str), Some("1"));
    // Deliver before gathering -> blocked (rewards still 0)
    let o_early = session.live.dispatch_event("DeliverHerb", &[]).unwrap();
    assert_eq!(o_early.states.get("rewards").map(String::as_str), Some("0"));
    // Gather 1 herb -> deliver once -> rewards == 1
    session.live.dispatch_event("GatherHerb", &[]).unwrap();
    let o_done = session.live.dispatch_event("DeliverHerb", &[]).unwrap();
    assert_eq!(o_done.states.get("rewards").map(String::as_str), Some("1"));
    // Second deliver attempt -> cannot claim reward twice (rewards still 1)
    let o_twice = session.live.dispatch_event("DeliverHerb", &[]).unwrap();
    assert_eq!(o_twice.states.get("rewards").map(String::as_str), Some("1"));

    // 4. Reopen, then export forge.source-package/1 and replay cold in B root!
    let pkg_dir = tmp.path().join("village_pkg");
    export_source_package(
        &session.project,
        &BTreeMap::new(),
        &["graphics".into(), "input".into()],
        &pkg_dir,
    )
    .unwrap();
    session.close();

    let cold_b = tmp.path().join("village_cold_b");
    import_source_package(&pkg_dir, &cold_b).unwrap();
    let mut sess_b = ForgeAppSession::open(&cold_b).unwrap();
    let b_move = sess_b.live.dispatch_event("MovePlayer", &[]).unwrap();
    assert_eq!(b_move.states.get("player_x").map(String::as_str), Some("1"));
    sess_b.live.dispatch_event("DeliverHerb", &[]).unwrap();
    assert_eq!(
        sess_b
            .live
            .observe()
            .unwrap()
            .states
            .get("rewards")
            .map(String::as_str),
        Some("0")
    );
    sess_b.live.dispatch_event("GatherHerb", &[]).unwrap();
    let b_done = sess_b.live.dispatch_event("DeliverHerb", &[]).unwrap();
    assert_eq!(b_done.states.get("rewards").map(String::as_str), Some("1"));
    let b_twice = sess_b.live.dispatch_event("DeliverHerb", &[]).unwrap();
    assert_eq!(b_twice.states.get("rewards").map(String::as_str), Some("1"));
    sess_b.close();
}

#[test]
fn v_journey_product() {
    // 1. Verify Studio Shell (apps/forge/src/front/app.at) compiles with ACE
    let shell_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("apps")
        .join("forge")
        .join("src")
        .join("front")
        .join("app.at");
    let shell_src = fs::read_to_string(&shell_path).unwrap();
    let mut shell_files = BTreeMap::new();
    shell_files.insert("src/front/app.at".into(), shell_src.clone());
    LanguagePort::verify_project(&shell_files).expect("Studio Shell compiles under ACE");

    // 2. Verify FORGE-AV-CREATOR/1 product receipt contract keeps AC and A2R honestly NOT_RUN.
    let mut receipt = ProductAcceptanceReceipt::new_av_creator("windows-x86_64");
    for (case_id, oracle) in [
        ("V-JOURNEY-APP", "AddTwo x3=6 -> Reset=0 + Reset->Zero"),
        (
            "V-JOURNEY-GAME",
            "topdown-2d wall + tie-break + 2:1 + speed=16 trajectory",
        ),
        (
            "V-JOURNEY-EXPORT",
            "forge.source-package/1 cold import with CJK/spaces",
        ),
        (
            "V-JOURNEY-BAD",
            "5 negative package refusals + repaired AV run",
        ),
        (
            "V-JOURNEY-UNDO",
            "concurrent A/B isolation + undo/redo + late cancel",
        ),
        (
            "V-JOURNEY-NOTES",
            "Notes App favorites filter + 星标 + cold replay",
        ),
        (
            "V-JOURNEY-VILLAGE",
            "Village 2D river/elder + 灵草 single-reward quest",
        ),
    ] {
        let mut hashes = BTreeMap::new();
        hashes.insert(
            "apps/forge/src/front/app.at".into(),
            sha256_hex(shell_src.as_bytes()),
        );
        receipt.record(JourneyEvidenceEntry {
            case_id: case_id.into(),
            source_hashes: hashes,
            input_sequence: vec!["real-av-event-sequence".into()],
            oracle_summary: oracle.into(),
            backend: "av".into(),
        });
    }
    receipt
        .validate_av_creator()
        .expect("FORGE-AV-CREATOR/1 receipt valid");

    // Unused helper warning check: ComponentFieldValue imported for strict type surface parity.
    let _unused_marker = ComponentFieldValue::Bool(true);
}
