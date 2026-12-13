use ace_av::age_component::ComponentFieldValue;
use forge_app::world3d::init_dusk_island_project;
use forge_app::{ForgeAppError, ForgeAppSession, InteractionMode};
use forge_outputs::{A2rWidgetRunner, AcWidgetRunner, GateError, OutputBackend, OutputError};
use forge_project::{EditIntent, EditKind, SourceKey};
use forge_runtime::live::{LiveAcceptOutcome, PreservationAllowlist};
use forge_runtime::world3d::{World3dOwnerTracker, World3dPickOutcome};
use forge_runtime::LanguagePort;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

fn studio_shell_source() -> &'static str {
    include_str!("../../../apps/forge/src/front/app.at")
}

fn text_runtime_lib() -> PathBuf {
    if let Some(p) = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from) {
        if p.is_file() {
            return p;
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
        "../../../../../auto-lang/target/runtime-release/ac_text_runtime.lib",
    ] {
        let p = manifest_dir.join(rel);
        if p.is_file() {
            return p;
        }
    }
    panic!("ac_text_runtime.lib not found");
}

fn live_app_src(color: &str) -> String {
    format!(
        r#"// Unified Live App
widget App {{
    msg {{
        AppendA
        AppendB
    }}

    model {{
        var color str = "{color}"
        var input_text str = ""
        var hits int = 0
    }}

    view {{
        col {{
            text `Color: ${{.color}} | Input: ${{.input_text}}`
            button "AppendA" {{ onclick: .AppendA }}
            button "AppendB" {{ onclick: .AppendB }}
        }}
    }}

    on {{
        .AppendA -> {{
            .input_text = "甲"
            .hits += 1
        }}
        .AppendB -> {{
            .input_text = "甲乙"
            .hits += 1
        }}
    }}
}}
"#
    )
}

fn game_reset_src(player_x_decl: &str) -> String {
    format!(
        r#"// Unified Reset Gate Sample
widget App {{
    msg {{
        Start
        AdvanceQuest
    }}

    model {{
        {player_x_decl}
        var quest_stage str = "idle"
    }}

    view {{
        col {{
            text `X: ${{.player_x}} Stage: ${{.quest_stage}}`
            button "Start" {{ onclick: .Start }}
            button "Advance" {{ onclick: .AdvanceQuest }}
        }}
    }}

    on {{
        .Start -> {{
            .quest_stage = "started"
        }}
        .AdvanceQuest -> {{
            .quest_stage = "done"
        }}
    }}
}}
"#
    )
}

fn village_slot_src(bound: bool) -> String {
    format!(
        r#"// Village Export Slot Gate Sample
widget App {{
    msg {{
        EnterGame
        GainReward
    }}

    model {{
        var slot_bound bool = {bound}
        var status str = "{}"
        var rewards int = 0
    }}

    view {{
        col {{
            text `Status: ${{.status}} Rewards: ${{.rewards}}`
            button "进入游戏" {{ onclick: .EnterGame }}
            button "领奖" {{ onclick: .GainReward }}
        }}
    }}

    on {{
        .EnterGame -> {{
            .status = "山村可游玩中"
        }}
        .GainReward -> {{
            .rewards += 1
        }}
    }}
}}
"#,
        if bound {
            "山村可游玩中"
        } else {
            "pending 006"
        }
    )
}

#[test]
fn v_unify_live() {
    // Verify Studio Shell app.at with new PLAN-009 messages compiles cleanly under LanguagePort.
    LanguagePort::verify_project(&BTreeMap::from([(
        "apps/forge/src/front/app.at".into(),
        studio_shell_source().to_string(),
    )]))
    .expect("updated Studio shell app.at must compile");

    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("unify_live");
    fs::create_dir_all(dir.join("src/front")).unwrap();
    fs::write(dir.join("src/front/app.at"), live_app_src("blue")).unwrap();

    let mut session = ForgeAppSession::open(&dir).unwrap();
    let reg = session.registry.clone();
    session
        .enable_live_editing(PreservationAllowlist::default_app_and_game(), false)
        .unwrap();

    // 1. Live user input "甲"
    session.dispatch_live_event("AppendA", &[]).unwrap();

    // 2. Stage compatible color change "blue" -> "amber" in candidate preview
    let target = SourceKey::new(
        &session.project.revision.project_id,
        "app",
        "App",
        vec![],
        vec!["model".into(), "color".into()],
    );
    session
        .prepare_and_preview(EditIntent {
            base_revision: session.project.revision.clone(),
            target,
            kind: EditKind::SetLiteralString("amber".into()),
            commit_token: "unify-color-amber".into(),
        })
        .unwrap();

    // 3. Append "乙" while preview is pending -> must not be lost!
    session.dispatch_live_event("AppendB", &[]).unwrap();

    // 4. Unified accept_preview_live swaps without losing "甲乙" or re-firing handlers
    match session.accept_preview_live(None).unwrap() {
        LiveAcceptOutcome::Swapped { observation, .. } => {
            assert_eq!(
                observation.states.get("input_text"),
                Some(&ComponentFieldValue::Str("甲乙".into()))
            );
            assert_eq!(
                observation.states.get("color"),
                Some(&ComponentFieldValue::Str("amber".into()))
            );
            assert_eq!(observation.handler_counts.get("AppendB").copied(), Some(1));
        }
        other => panic!("expected Swapped, got {other:?}"),
    }

    // 5. Unified undo_live reverts color back to "blue" while preserving "甲乙"
    let undone = session.undo_live().unwrap();
    assert_eq!(
        undone.states.get("color"),
        Some(&ComponentFieldValue::Str("blue".into()))
    );
    assert_eq!(
        undone.states.get("input_text"),
        Some(&ComponentFieldValue::Str("甲乙".into()))
    );

    session.close();
    assert_eq!(reg.snapshot().active_sessions, 0);
    assert_eq!(reg.snapshot().active_staging_dirs, 0);
}

#[test]
fn v_unify_reset() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("unify_reset");
    fs::create_dir_all(dir.join("src/front")).unwrap();
    fs::write(
        dir.join("src/front/app.at"),
        game_reset_src("var player_x int = 3"),
    )
    .unwrap();

    let mut session = ForgeAppSession::open(&dir).unwrap();
    let reg = session.registry.clone();
    session
        .enable_live_editing(PreservationAllowlist::default_app_and_game(), true)
        .unwrap();
    session.dispatch_live_event("AdvanceQuest", &[]).unwrap();

    let key = SourceKey::new(
        &session.project.revision.project_id,
        "app",
        "App",
        vec![],
        vec!["model".into(), "player_x".into()],
    );
    session
        .prepare_and_preview(EditIntent {
            base_revision: session.project.revision.clone(),
            target: key,
            kind: EditKind::ReplaceFileContent(game_reset_src("var player_x str = \"three\"")),
            commit_token: "unify-incomp".into(),
        })
        .unwrap();

    // Incompatible schema change returns NeedsResetConfirmation and leaves old live session running
    let gate = session.accept_preview_live(None).unwrap();
    assert!(matches!(
        gate,
        LiveAcceptOutcome::NeedsResetConfirmation { .. }
    ));
    assert!(session.pending_reset.is_some());
    assert_eq!(
        session
            .live_observation()
            .unwrap()
            .states
            .get("quest_stage"),
        Some(&ComponentFieldValue::Str("done".into()))
    );

    // Cancel clears pending reset and preserves running state
    session.cancel_incompatible_reset();
    assert!(session.pending_reset.is_none());
    assert_eq!(
        session
            .live_observation()
            .unwrap()
            .states
            .get("quest_stage"),
        Some(&ComponentFieldValue::Str("done".into()))
    );

    // Stage again and confirm explicit Stop/Run reset
    let key2 = SourceKey::new(
        &session.project.revision.project_id,
        "app",
        "App",
        vec![],
        vec!["model".into(), "player_x".into()],
    );
    session
        .prepare_and_preview(EditIntent {
            base_revision: session.project.revision.clone(),
            target: key2,
            kind: EditKind::ReplaceFileContent(game_reset_src("var player_x str = \"three\"")),
            commit_token: "unify-incomp-confirm".into(),
        })
        .unwrap();
    assert!(matches!(
        session.accept_preview_live(None).unwrap(),
        LiveAcceptOutcome::NeedsResetConfirmation { .. }
    ));
    let reset_obs = session.confirm_incompatible_reset(None, true).unwrap();
    assert_eq!(
        reset_obs.states.get("player_x"),
        Some(&ComponentFieldValue::Str("three".into()))
    );
    assert_eq!(reset_obs.start_count, 2);

    session.close();
    assert_eq!(reg.snapshot().active_sessions, 0);
}

#[test]
fn v_unify_export() {
    let tmp = TempDir::new().unwrap();
    let unbound_dir = tmp.path().join("unbound_proj");
    fs::create_dir_all(unbound_dir.join("src/front")).unwrap();
    fs::write(
        unbound_dir.join("src/front/app.at"),
        village_slot_src(false),
    )
    .unwrap();

    let unbound_sess = ForgeAppSession::open(&unbound_dir).unwrap();
    let out_ac = tmp.path().join("out_ac");
    let out_a2r = tmp.path().join("out_a2r");
    let grants = vec![
        "graphics".into(),
        "input".into(),
        "ac.runtime.text.v1".into(),
    ];

    // Unbound EnterGame slot must be blocked before build via unified export_product
    let err = unbound_sess
        .export_product(
            OutputBackend::Ac,
            &out_ac,
            Some(text_runtime_lib()),
            grants.clone(),
            &BTreeMap::new(),
            false,
        )
        .unwrap_err();
    assert!(matches!(
        err,
        ForgeAppError::Output(OutputError::Gate(GateError::UnboundCreationSlot(ref d)))
            if d.action == "EnterGame"
    ));
    unbound_sess.close();

    // Bound project exports cleanly to both AC and A2R cold runners via unified export_product
    let bound_dir = tmp.path().join("bound_proj");
    fs::create_dir_all(bound_dir.join("src/front")).unwrap();
    fs::write(bound_dir.join("src/front/app.at"), village_slot_src(true)).unwrap();
    let bound_sess = ForgeAppSession::open(&bound_dir).unwrap();

    let m_ac = bound_sess
        .export_product(
            OutputBackend::Ac,
            &out_ac,
            Some(text_runtime_lib()),
            grants.clone(),
            &BTreeMap::new(),
            false,
        )
        .unwrap();
    assert!(!m_ac.uses_av_fallback);
    let r_ac = AcWidgetRunner::load_cold(&out_ac).unwrap();
    r_ac.dispatch("EnterGame").unwrap();
    r_ac.dispatch("GainReward").unwrap();
    assert_eq!(r_ac.read_i32("rewards").unwrap(), 1);

    let m_a2r = bound_sess
        .export_product(
            OutputBackend::A2r,
            &out_a2r,
            Some(text_runtime_lib()),
            grants,
            &BTreeMap::new(),
            false,
        )
        .unwrap();
    assert!(!m_a2r.uses_av_fallback);
    let r_a2r = A2rWidgetRunner::load_cold(&out_a2r).unwrap();
    r_a2r.dispatch("GainReward").unwrap();
    assert_eq!(r_a2r.read_i32("rewards").unwrap(), 1);

    bound_sess.close();
}

#[test]
fn v_unify_world3d() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("unify_3d");
    let tracker = World3dOwnerTracker::new();
    let (mut session, mut initial_world) = init_dusk_island_project(&dir, false, &tracker).unwrap();
    initial_world.close();

    session.attach_world3d(&tracker).unwrap();
    assert_eq!(tracker.snapshot().active_viewports, 1);

    let b_pos = session
        .world3d
        .as_ref()
        .unwrap()
        .instances()
        .iter()
        .find(|i| i.instance_name == "lighthouse_b")
        .unwrap()
        .position;
    let b_pt = session
        .world3d
        .as_ref()
        .unwrap()
        .project_world_to_logical(b_pos)
        .unwrap();
    let rev_seq = session.world3d.as_ref().unwrap().revision_seq;

    // Play mode refuses editor pick cleanly
    session.set_mode(InteractionMode::Play);
    assert!(matches!(
        session.pick_world3d(b_pt, rev_seq, false),
        Err(ForgeAppError::DisallowedInPlayMode)
    ));

    // Edit mode picks lighthouse_b and populates unified Selection + Inspector
    session.set_mode(InteractionMode::Edit);
    match session.pick_world3d(b_pt, rev_seq, false).unwrap() {
        World3dPickOutcome::Instance { instance_name, .. } => {
            assert_eq!(instance_name, "lighthouse_b");
        }
        other => panic!("expected lighthouse_b, got {other:?}"),
    }
    assert!(session.selection.is_some());
    assert!(session.inspector.is_some());

    session.close();
    assert_eq!(tracker.snapshot().active_viewports, 0);
    assert_eq!(tracker.snapshot().active_assets, 0);
}
