use forge_app::{DispatchAction, ForgeAppSession, InteractionMode, PointerReceiver};
use forge_project::{EditIntent, EditKind, SourceKey};
use forge_runtime::{
    HitElement, HitLayer, LanguagePort, PreviewGrants, PreviewRequest, PreviewSession,
    ViewportTransform,
};
use std::collections::BTreeMap;
use std::fs;
use tempfile::TempDir;

const COUNTER_SRC: &str = include_str!("../../../fixtures/plan001/counter/src/front/app.at");
const SHAPES_RES: &str = include_str!("../../../fixtures/plan001/shapes2d/src/resources.at");
const SHAPES_DEF: &str = include_str!("../../../fixtures/plan001/shapes2d/src/shapes.at");
const SHAPES_MAIN: &str = include_str!("../../../fixtures/plan001/shapes2d/src/main.at");
const FORGE_SHELL_SRC: &str = include_str!("../../../apps/forge/src/front/app.at");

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
fn v_project_mode() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("mode_counter");
    copy_counter(&dir);

    let mut app = ForgeAppSession::open(&dir).expect("open ForgeAppSession");
    // Register a text input overlay to test non-penetration
    app.register_extra_hit_element(HitElement {
        kind: HitLayer::Ui,
        bounds: [300.0, 20.0, 180.0, 32.0],
        z_order: 500,
        visible: true,
        source_key: None,
        instance_path: vec!["prompt_input".into()],
        readonly_reason: None,
        action_msg: Some("Inc".into()), // even if overlapping, is_text_input must capture first!
        is_text_input: true,
        creation_slot: None,
    });

    // 1. Create mode (default): clicking "+" increments count 0 -> 1
    assert_eq!(app.dispatcher.mode, InteractionMode::Create);
    assert!(app.dispatcher.editor_chrome_visible);
    let act1 = app.click_element_by_label("+", false).unwrap();
    assert!(matches!(act1, DispatchAction::ProductAction { ref msg } if msg == "Inc"));
    assert_eq!(app.live.observe().unwrap().states["count"], "1");

    // 2. Edit mode: clicking "+" selects object and opens inspector; count stays 1 (delta = 0)
    app.set_mode(InteractionMode::Edit);
    let act2 = app.click_element_by_label("+", false).unwrap();
    assert!(matches!(
        act2,
        DispatchAction::Selected {
            open_inspector: true,
            ..
        }
    ));
    assert!(app.dispatcher.inspector_open);
    assert!(app.inspector.is_some());
    assert_eq!(app.live.observe().unwrap().states["count"], "1");

    // 3. Play mode: chrome hidden, clicking "+" increments count 1 -> 2; Alt+Click still executes product!
    app.set_mode(InteractionMode::Play);
    assert!(!app.dispatcher.editor_chrome_visible);
    assert!(!app.dispatcher.inspector_open);
    let act3 = app.click_element_by_label("+", true).unwrap();
    assert!(matches!(act3, DispatchAction::ProductAction { ref msg } if msg == "Inc"));
    assert_eq!(app.live.observe().unwrap().states["count"], "2");

    // 4. Create mode + Alt+Click (or Pick toggle): selects "+" without incrementing count (stays 2)
    app.set_mode(InteractionMode::Create);
    let act4 = app.click_element_by_label("+", true).unwrap();
    assert!(matches!(
        act4,
        DispatchAction::Selected {
            open_inspector: true,
            ..
        }
    ));
    assert_eq!(app.live.observe().unwrap().states["count"], "2");

    // Pick tool toggle also selects without executing
    app.dispatcher.set_pick_tool(true);
    let act4b = app.click_element_by_label("+", false).unwrap();
    assert!(matches!(act4b, DispatchAction::Selected { .. }));
    assert_eq!(app.live.observe().unwrap().states["count"], "2");

    // 5. Text input click does NOT penetrate to product
    let act_input = app.click_at([350.0, 35.0], false).unwrap();
    assert!(matches!(act_input, DispatchAction::TextInputFocused { .. }));
    assert_eq!(app.live.observe().unwrap().states["count"], "2");

    // 6. Focus loss and mode switch release active pointer capture
    let elements = app.hit_elements();
    let rec = app
        .dispatcher
        .pointer_down(&app.viewport, [40.0, 40.0], false, &elements);
    assert_ne!(rec, PointerReceiver::Blank);
    assert!(app.dispatcher.active_pointer_capture.is_some());
    app.dispatcher.on_focus_lost();
    assert!(app.dispatcher.active_pointer_capture.is_none());
    assert!(!app.dispatcher.pick_tool_active);

    app.close();
}

#[test]
fn v_project_real_e2e() {
    let tmp = TempDir::new().unwrap();

    // Part A: Verify apps/forge/src/front/app.at (AutoForge studio shell) compiles & runs on real ACE/AV
    let mut shell_files = BTreeMap::new();
    shell_files.insert("apps/forge/src/front/app.at".into(), FORGE_SHELL_SRC.into());
    LanguagePort::verify_project(&shell_files).expect("Forge studio shell app.at must verify");
    let mut shell_sess = PreviewSession::start(
        PreviewRequest {
            project_id: "forge-shell".into(),
            revision_seq: 1,
            candidate_files: shell_files,
            candidate_assets: BTreeMap::new(),
            grants: PreviewGrants::default_minimal(),
            viewport: ViewportTransform::default(),
        },
        None,
    )
    .expect("Forge studio shell must run in AV PreviewSession");
    let sh_obs1 = shell_sess.dispatch_event("ModeEdit", &[]).unwrap();
    assert_eq!(sh_obs1.states["mode"], "Edit");
    let sh_obs2 = shell_sess.dispatch_event("AcceptChange", &[]).unwrap();
    assert_eq!(sh_obs2.states["revision_seq"], "1");
    shell_sess.close();

    // Part B: Counter open -> select -> edit -> isolated preview -> accept -> undo -> redo -> close -> reopen
    let counter_dir = tmp.path().join("e2e_counter");
    copy_counter(&counter_dir);
    let mut app = ForgeAppSession::open(&counter_dir).unwrap();
    let pid = app.project.revision.project_id.clone();

    app.set_mode(InteractionMode::Edit);
    app.click_element_by_label("Reset", false).unwrap();
    let key = app.validate_current_selection().unwrap();
    app.set_prompt_context("rename reset button").unwrap();
    assert_eq!(
        app.inspector.as_ref().unwrap().prompt_buffer,
        "rename reset button"
    );

    // Prepare isolated candidate preview changing "Reset" -> "Clear"
    let cand_obs = app
        .prepare_and_preview(EditIntent {
            base_revision: app.project.revision.clone(),
            target: key,
            kind: EditKind::SetLiteralString("Clear".into()),
            commit_token: "e2e-c1".into(),
        })
        .unwrap();
    app.dispatch_candidate_event("Inc", &[]).unwrap();
    // Live session business count is untouched by candidate preview!
    assert_eq!(app.live.observe().unwrap().states["count"], "0");
    assert_ne!(
        cand_obs.framebuffer_hash,
        app.live.observe().unwrap().framebuffer_hash
    );

    // Accept -> persists + restarts live
    let rev2 = app.accept_preview(None).unwrap();
    assert_eq!(rev2.seq, 2);
    assert!(app.project.source_files["src/front/app.at"].contains("button \"Clear\""));

    // Undo -> back to "Reset", then Redo -> back to "Clear"
    app.undo().unwrap();
    assert!(app.project.source_files["src/front/app.at"].contains("button \"Reset\""));
    app.redo().unwrap();
    assert!(app.project.source_files["src/front/app.at"].contains("button \"Clear\""));

    let registry = app.registry.clone();
    app.close();
    assert_eq!(registry.snapshot().active_sessions, 0);
    assert_eq!(registry.snapshot().active_staging_dirs, 0);

    let reopened = ForgeAppSession::open(&counter_dir).unwrap();
    assert!(reopened.project.source_files["src/front/app.at"].contains("button \"Clear\""));
    assert_eq!(reopened.project.revision.project_id, pid);
    reopened.close();

    // Part C: 2D multi-instance scene e2e
    let shapes_dir = tmp.path().join("e2e_shapes");
    copy_shapes2d(&shapes_dir);
    let mut sapp = ForgeAppSession::open(&shapes_dir).unwrap();
    let spid = sapp.project.revision.project_id.clone();

    sapp.set_mode(InteractionMode::Edit);
    sapp.click_element_by_label("red_disc", false).unwrap();
    let insp = sapp.inspector.as_ref().unwrap();
    assert!(insp.properties.iter().any(|p| p.label == "x"));

    let red_x = SourceKey::new(
        &spid,
        "main",
        "Main",
        vec!["red_disc".into()],
        vec!["x".into()],
    );
    let s_cand = sapp
        .prepare_and_preview(EditIntent {
            base_revision: sapp.project.revision.clone(),
            target: red_x,
            kind: EditKind::SetLiteralNumber("55.0".into()),
            commit_token: "e2e-s1".into(),
        })
        .unwrap();
    let cand_red = s_cand
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "red_disc")
        .unwrap();
    assert!((cand_red.x - 55.0).abs() < 1e-4);

    sapp.accept_preview(None).unwrap();
    let live_obs = sapp.live.observe().unwrap();
    let live_red = live_obs
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "red_disc")
        .unwrap();
    let live_green = live_obs
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "green_disc")
        .unwrap();
    assert!((live_red.x - 55.0).abs() < 1e-4);
    assert!((live_green.x - 25.0).abs() < 1e-4);

    let sreg = sapp.registry.clone();
    sapp.close();
    assert_eq!(sreg.snapshot().active_sessions, 0);
    assert_eq!(sreg.snapshot().total_runs, sreg.snapshot().total_stops);
}
