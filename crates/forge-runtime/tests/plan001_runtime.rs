use forge_project::{EditIntent, EditKind, ForgeProject, SourceKey};
use forge_runtime::preview::OwnerRegistry;
use forge_runtime::selection::{pick_at, validate_selection};
use forge_runtime::{
    HitElement, HitLayer, LanguagePort, PreviewGrants, PreviewRequest, PreviewSession,
    RuntimeError, ViewportTransform,
};
use std::collections::BTreeMap;
use std::fs;
use tempfile::TempDir;

const COUNTER_SRC: &str = include_str!("../../../fixtures/plan001/counter/src/front/app.at");
const SHAPES_RES: &str = include_str!("../../../fixtures/plan001/shapes2d/src/resources.at");
const SHAPES_DEF: &str = include_str!("../../../fixtures/plan001/shapes2d/src/shapes.at");
const SHAPES_MAIN: &str = include_str!("../../../fixtures/plan001/shapes2d/src/main.at");

fn copy_counter(root: &std::path::Path) {
    let dest = root.join("src/front/app.at");
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(dest, COUNTER_SRC).unwrap();
}

fn copy_shapes2d(root: &std::path::Path) {
    let src_dir = root.join("src");
    fs::create_dir_all(&src_dir).unwrap();
    fs::write(src_dir.join("resources.at"), SHAPES_RES).unwrap();
    fs::write(src_dir.join("shapes.at"), SHAPES_DEF).unwrap();
    fs::write(src_dir.join("main.at"), SHAPES_MAIN).unwrap();
}

#[test]
fn v_project_real() {
    let registry = OwnerRegistry::default();
    let tmp = TempDir::new().unwrap();

    // 1. Real AV Counter execution & edit verification
    let counter_dir = tmp.path().join("counter");
    copy_counter(&counter_dir);
    let proj = ForgeProject::open(&counter_dir).unwrap();
    let pid = proj.revision.project_id.clone();

    let mut session = PreviewSession::start(
        PreviewRequest {
            project_id: pid.clone(),
            revision_seq: proj.revision.seq,
            candidate_files: proj.source_files.clone(),
            candidate_assets: proj.asset_files.clone(),
            grants: PreviewGrants::default_minimal(),
            viewport: ViewportTransform::default(),
        },
        Some(registry.clone()),
    )
    .expect("start Counter AV session");
    assert!(session.staging_dir_exists());

    // Dispatch real Inc 3 times -> count == "3", text == "Counter: 3", then Reset -> "0"
    session.dispatch_event("Inc", &[]).unwrap();
    session.dispatch_event("Inc", &[]).unwrap();
    let obs3 = session.dispatch_event("Inc", &[]).unwrap();
    assert_eq!(obs3.states.get("count").map(String::as_str), Some("3"));
    assert_eq!(obs3.texts[0], "Counter: 3");

    let obs0 = session.dispatch_event("Reset", &[]).unwrap();
    assert_eq!(obs0.states.get("count").map(String::as_str), Some("0"));
    assert_eq!(obs0.texts[0], "Counter: 0");

    // Unauthorized grants must be denied
    let denied = PreviewSession::start(
        PreviewRequest {
            project_id: pid.clone(),
            revision_seq: proj.revision.seq,
            candidate_files: proj.source_files.clone(),
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants {
                graphics: true,
                input: true,
                net: true,
                file_write: false,
            },
            viewport: ViewportTransform::default(),
        },
        Some(registry.clone()),
    );
    assert!(matches!(denied.err(), Some(RuntimeError::GrantDenied(_))));

    // Edit Reset label -> "Zero", verify isolated preview changes framebuffer & source hash
    let reset_key = SourceKey::new(
        &pid,
        "app",
        "App",
        vec![],
        vec![
            "view".into(),
            "col[0]".into(),
            "row[0]".into(),
            "button[Reset]".into(),
        ],
    );
    let cs = proj
        .plan_edit(&EditIntent {
            base_revision: proj.revision.clone(),
            target: reset_key,
            kind: EditKind::SetLiteralString("Zero".into()),
            commit_token: "rt-1".into(),
        })
        .unwrap();
    let cand_files = proj.preview_files_for_changeset(&cs).unwrap();
    let mut cand_session = PreviewSession::start(
        PreviewRequest {
            project_id: pid.clone(),
            revision_seq: proj.revision.seq,
            candidate_files: cand_files,
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport: ViewportTransform::default(),
        },
        Some(registry.clone()),
    )
    .unwrap();
    let cand_obs = cand_session.observe().unwrap();
    assert_ne!(cand_obs.framebuffer_hash, obs0.framebuffer_hash);
    assert_ne!(cand_obs.source_input_hash, obs0.source_input_hash);
    cand_session.close();
    session.close();
    assert!(matches!(
        session.dispatch_event("Inc", &[]),
        Err(RuntimeError::SessionClosed(_))
    ));

    // 2. Real AV 2D multi-instance shapes execution & edit verification
    let shapes_dir = tmp.path().join("shapes2d");
    copy_shapes2d(&shapes_dir);
    let mut sproj = ForgeProject::open(&shapes_dir).unwrap();
    let spid = sproj.revision.project_id.clone();

    let mut s_session = PreviewSession::start(
        PreviewRequest {
            project_id: spid.clone(),
            revision_seq: sproj.revision.seq,
            candidate_files: sproj.source_files.clone(),
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport: ViewportTransform::default(),
        },
        Some(registry.clone()),
    )
    .unwrap();
    let s_obs1 = s_session.observe().unwrap();
    let red1 = s_obs1
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "red_disc")
        .unwrap();
    let green1 = s_obs1
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "green_disc")
        .unwrap();
    assert!((red1.x - (-20.0)).abs() < 1e-4);
    assert!((green1.x - 25.0).abs() < 1e-4);

    // Edit red_disc.x -> 40.0; verify ONLY red_disc moves in AV observation & framebuffer changes
    let red_x = SourceKey::new(
        &spid,
        "main",
        "Main",
        vec!["red_disc".into()],
        vec!["x".into()],
    );
    let scs = sproj
        .plan_edit(&EditIntent {
            base_revision: sproj.revision.clone(),
            target: red_x,
            kind: EditKind::SetLiteralNumber("40.0".into()),
            commit_token: "rt-2d".into(),
        })
        .unwrap();
    sproj.apply_changeset(&scs, None).unwrap();
    let mut s_session2 = PreviewSession::start(
        PreviewRequest {
            project_id: spid,
            revision_seq: sproj.revision.seq,
            candidate_files: sproj.source_files.clone(),
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport: ViewportTransform::default(),
        },
        Some(registry.clone()),
    )
    .unwrap();
    let s_obs2 = s_session2.observe().unwrap();
    let red2 = s_obs2
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "red_disc")
        .unwrap();
    let green2 = s_obs2
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "green_disc")
        .unwrap();
    assert!((red2.x - 40.0).abs() < 1e-4);
    assert!((green2.x - 25.0).abs() < 1e-4);
    assert_ne!(s_obs2.framebuffer_hash, s_obs1.framebuffer_hash);

    // Verify bad source diagnostics point to original file & span
    let mut bad_files = BTreeMap::new();
    bad_files.insert(
        "src/app.at".into(),
        "widget Bad { model { var a int = \"wrong\" } }".into(),
    );
    let diags = LanguagePort::verify_project(&bad_files).err().unwrap();
    assert_eq!(diags[0].rel_path, "src/app.at");

    s_session.close();
    s_session2.close();
    let snap = registry.snapshot();
    assert_eq!(snap.active_sessions, 0);
    assert_eq!(snap.active_staging_dirs, 0);
    assert_eq!(snap.total_runs, snap.total_stops);
}

#[test]
fn v_project_pick() {
    let registry = OwnerRegistry::default();
    let tmp = TempDir::new().unwrap();
    let shapes_dir = tmp.path().join("shapes_pick");
    copy_shapes2d(&shapes_dir);

    let mut proj = ForgeProject::open(&shapes_dir).unwrap();
    let pid = proj.revision.project_id.clone();

    let viewport = ViewportTransform {
        width: 800.0,
        height: 600.0,
        pan_x: 10.0,
        pan_y: -5.0,
        zoom: 2.0,
        scale_factor: 1.0,
    };

    let mut session = PreviewSession::start(
        PreviewRequest {
            project_id: pid.clone(),
            revision_seq: proj.revision.seq,
            candidate_files: proj.source_files.clone(),
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport,
        },
        Some(registry.clone()),
    )
    .unwrap();

    let mut elements = session.hit_elements();
    // Add an occluding UI overlay and an unmapped synthetic badge
    let unmapped_badge = HitElement {
        kind: HitLayer::SyntheticReadOnly,
        bounds: [10.0, 10.0, 60.0, 24.0],
        z_order: 10,
        visible: true,
        source_key: None,
        instance_path: vec!["fps_overlay".into()],
        readonly_reason: Some("synthetic runtime telemetry".into()),
        action_msg: None,
        is_text_input: false,
        creation_slot: None,
    };
    elements.push(unmapped_badge);

    // 1. Unmapped synthetic badge returns readonly selection with no SourceKey
    let sel_badge = pick_at(
        &pid,
        proj.revision.seq,
        session.session_id,
        session.frame_seq,
        &viewport,
        [25.0, 20.0],
        &elements,
    )
    .unwrap();
    assert!(sel_badge.is_readonly);
    assert!(sel_badge.source_key.is_none());
    assert!(matches!(
        validate_selection(&sel_badge, &session, &proj.source_index),
        Err(RuntimeError::ReadOnlySelection(_, _))
    ));

    // 2. Pick green_disc under panned+zoomed viewport: green_disc is at world (25, -15)
    // Screen x = 400 + (25 - 10) * 2 = 430, y = 300 - (-15 - (-5)) * 2 = 320
    let sel_green = pick_at(
        &pid,
        proj.revision.seq,
        session.session_id,
        session.frame_seq,
        &viewport,
        [430.0, 320.0],
        &elements,
    )
    .expect("hit green_disc under zoom/pan");
    assert_eq!(sel_green.instance_path, vec!["green_disc".to_string()]);
    assert!(validate_selection(&sel_green, &session, &proj.source_index).is_ok());

    // 3. Delete green_disc from source and commit new revision -> old selection rejected
    let updated_main = SHAPES_MAIN.replace(
        "        Disc green_disc {\n            x: 25.0\n            y: -15.0\n            diameter: 24.0\n            tint: resources.green_alpha\n        }\n",
        "",
    );
    let main_key = SourceKey::new(&pid, "main", "Main", vec![], vec![]);
    let del_cs = proj
        .plan_edit(&EditIntent {
            base_revision: proj.revision.clone(),
            target: main_key,
            kind: EditKind::ReplaceFileContent(updated_main),
            commit_token: "del-green".into(),
        })
        .unwrap();
    proj.apply_changeset(&del_cs, None).unwrap();
    assert!(validate_selection(&sel_green, &session, &proj.source_index).is_err());

    // 4. Restart session on new revision, re-select red_disc -> valid!
    session.close();
    let mut session2 = PreviewSession::start(
        PreviewRequest {
            project_id: pid.clone(),
            revision_seq: proj.revision.seq,
            candidate_files: proj.source_files.clone(),
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport,
        },
        Some(registry.clone()),
    )
    .unwrap();
    let elements2 = session2.hit_elements();
    // red_disc at world (-20, 10) -> sx = 400 + (-20 - 10)*2 = 340, sy = 300 - (10 - (-5))*2 = 270
    let sel_red = pick_at(
        &pid,
        proj.revision.seq,
        session2.session_id,
        session2.frame_seq,
        &viewport,
        [340.0, 270.0],
        &elements2,
    )
    .expect("re-select red_disc");
    assert_eq!(sel_red.instance_path, vec!["red_disc".to_string()]);
    assert!(validate_selection(&sel_red, &session2, &proj.source_index).is_ok());

    session2.close();
    let snap = registry.snapshot();
    assert_eq!(snap.active_sessions, 0);
    assert_eq!(snap.active_staging_dirs, 0);
    assert_eq!(snap.total_runs, snap.total_stops);
}
