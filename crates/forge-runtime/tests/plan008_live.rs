use ace_av::age_component::ComponentFieldValue;
use forge_project::{Changeset, FileEdit, FileEditKind, ForgeProject, PublishFault};
use forge_runtime::live::{
    AssetCompletionOutcome, AssetGenerationManager, CompatibilityDecision, LiveAcceptOutcome,
    LiveEditSession, LiveError, PreservationAllowlist,
};
use forge_runtime::preview::OwnerRegistry;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn app_src(color: &str) -> String {
    format!(
        r#"// Live Editing App Sample
widget App {{
    msg {{
        AppendA
        AppendB
    }}

    model {{
        var color str = "{color}"
        var input_text str = ""
        var submit_hits int = 0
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
            .submit_hits += 1
        }}
        .AppendB -> {{
            .input_text = "甲乙"
            .submit_hits += 1
        }}
    }}
}}
"#
    )
}

fn game_src(appearance: &str, player_x_decl: &str) -> String {
    format!(
        r#"// Live Editing Game Sample
widget App {{
    msg {{
        Start
        SetupMission
        ContinueQuest
    }}

    model {{
        var appearance str = "{appearance}"
        {player_x_decl}
        var player_y int = 4
        var quest_accepted bool = false
        var quest_stage str = "idle"
        var camera_angle int = 30
        var started bool = false
        var non_allowlisted_side_effect int = 0
    }}

    view {{
        col {{
            text `Look: ${{.appearance}} Pos: (${{.player_x}},${{.player_y}}) Quest: ${{.quest_stage}} Cam: ${{.camera_angle}}`
            button "Start" {{ onclick: .Start }}
            button "SetupMission" {{ onclick: .SetupMission }}
            button "ContinueQuest" {{ onclick: .ContinueQuest }}
        }}
    }}

    on {{
        .Start -> {{
            .started = true
            .non_allowlisted_side_effect += 1
        }}
        .SetupMission -> {{
            .quest_accepted = true
            .quest_stage = "accepted"
        }}
        .ContinueQuest -> {{
            if .quest_accepted {{
                .quest_stage = "completed"
            }}
        }}
    }}
}}
"#
    )
}

fn write_project(dir: &Path, src: &str) -> ForgeProject {
    fs::create_dir_all(dir.join("src/front")).unwrap();
    fs::write(dir.join("src/front/app.at"), src).unwrap();
    ForgeProject::open(dir).unwrap()
}

fn make_modify_changeset(project: &ForgeProject, new_src: String, token: &str) -> Changeset {
    Changeset {
        base_revision: project.revision.clone(),
        edits: vec![FileEdit {
            rel_path: "src/front/app.at".into(),
            kind: FileEditKind::Modify,
            new_bytes: new_src.into_bytes(),
            expected_base_sha: project.revision.files.get("src/front/app.at").cloned(),
        }],
        assets: vec![],
        description: format!("live edit {token}"),
        commit_token: token.into(),
    }
}

fn valid_png_with_tag(tag: &[u8]) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\nIHDR".to_vec();
    bytes.extend_from_slice(tag);
    bytes
}

#[test]
fn v_live_app() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("live_app");
    let mut project = write_project(&dir, &app_src("blue"));
    let registry = OwnerRegistry::default();
    let allowlist = PreservationAllowlist::default_app_and_game();

    let mut live = LiveEditSession::open(&project, allowlist, registry.clone(), false).unwrap();
    let obs1 = live.dispatch_live("AppendA", &[]).unwrap();
    assert_eq!(
        obs1.states.get("input_text"),
        Some(&ComponentFieldValue::Str("甲".into()))
    );

    // Begin preview of color change in isolation ("blue" -> "amber")
    let new_src = app_src("amber");
    let mut cand_files = BTreeMap::new();
    cand_files.insert("src/front/app.at".into(), new_src.clone());
    let compat = live
        .begin_candidate_preview(&cand_files, &project.asset_files, false)
        .unwrap();
    assert!(matches!(compat, CompatibilityDecision::Compatible { .. }));

    // Append "乙" AFTER color preview opened!
    let obs2 = live.dispatch_live("AppendB", &[]).unwrap();
    assert_eq!(
        obs2.states.get("input_text"),
        Some(&ComponentFieldValue::Str("甲乙".into()))
    );
    assert_eq!(obs2.handler_counts.get("AppendB").copied(), Some(1));

    // Accept at controlled frame boundary -> latest "甲乙" stays, color becomes "amber", no duplicate handler
    let cs = make_modify_changeset(&project, new_src, "app-color-amber");
    let outcome = live
        .accept_preview_at_frame_boundary(&mut project, &cs, None)
        .unwrap();
    match outcome {
        LiveAcceptOutcome::Swapped { observation, .. } => {
            assert_eq!(
                observation.states.get("input_text"),
                Some(&ComponentFieldValue::Str("甲乙".into()))
            );
            assert_eq!(
                observation.states.get("color"),
                Some(&ComponentFieldValue::Str("amber".into()))
            );
            assert!(observation.texts.join("\n").contains("Color: amber"));
            assert!(observation.texts.join("\n").contains("Input: 甲乙"));
            assert_eq!(
                observation.handler_counts.get("AppendB").copied(),
                Some(1),
                "AppendB must not re-fire during live swap"
            );
        }
        other => panic!("expected compatible swap, got {other:?}"),
    }

    // Undo color edit -> reverts color to "blue" while preserving user input "甲乙"!
    let reverted = live.undo_preserving_live_state(&mut project).unwrap();
    assert_eq!(
        reverted.states.get("color"),
        Some(&ComponentFieldValue::Str("blue".into()))
    );
    assert_eq!(
        reverted.states.get("input_text"),
        Some(&ComponentFieldValue::Str("甲乙".into()))
    );

    live.close();
    assert_eq!(registry.snapshot().active_sessions, 0);
    assert_eq!(registry.snapshot().active_staging_dirs, 0);
}

#[test]
fn v_live_game() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("live_game");
    let mut project = write_project(&dir, &game_src("emerald", "var player_x int = 3"));
    let registry = OwnerRegistry::default();
    let allowlist = PreservationAllowlist::default_app_and_game();

    // Cold boot runs Start once -> start_count == 1
    let mut live = LiveEditSession::open(&project, allowlist, registry.clone(), true).unwrap();
    let obs_boot = live.dispatch_live("SetupMission", &[]).unwrap();
    assert_eq!(obs_boot.start_count, 1);
    assert_eq!(
        obs_boot.states.get("player_x"),
        Some(&ComponentFieldValue::Int(3))
    );
    assert_eq!(
        obs_boot.states.get("player_y"),
        Some(&ComponentFieldValue::Int(4))
    );
    assert_eq!(
        obs_boot.states.get("quest_accepted"),
        Some(&ComponentFieldValue::Bool(true))
    );
    assert_eq!(
        obs_boot.states.get("camera_angle"),
        Some(&ComponentFieldValue::Int(30))
    );

    // Compatible appearance replacement ("emerald" -> "crimson") at paused frame boundary
    let compat_src = game_src("crimson", "var player_x int = 3");
    let mut cand = BTreeMap::new();
    cand.insert("src/front/app.at".into(), compat_src.clone());
    assert!(matches!(
        live.begin_candidate_preview(&cand, &project.asset_files, false)
            .unwrap(),
        CompatibilityDecision::Compatible { .. }
    ));

    let frame_before = live.frame_seq;
    let cs = make_modify_changeset(&project, compat_src, "game-appearance");
    let swap = live
        .accept_preview_at_frame_boundary(&mut project, &cs, None)
        .unwrap();
    match swap {
        LiveAcceptOutcome::Swapped {
            frame_seq,
            observation,
            ..
        } => {
            assert_eq!(frame_seq, frame_before + 1);
            assert_eq!(
                observation.states.get("player_x"),
                Some(&ComponentFieldValue::Int(3))
            );
            assert_eq!(
                observation.states.get("player_y"),
                Some(&ComponentFieldValue::Int(4))
            );
            assert_eq!(
                observation.states.get("quest_accepted"),
                Some(&ComponentFieldValue::Bool(true))
            );
            assert_eq!(
                observation.states.get("quest_stage"),
                Some(&ComponentFieldValue::Str("accepted".into()))
            );
            assert_eq!(
                observation.states.get("camera_angle"),
                Some(&ComponentFieldValue::Int(30))
            );
            assert_eq!(
                observation.states.get("appearance"),
                Some(&ComponentFieldValue::Str("crimson".into()))
            );
            // Start must NOT re-enter during compatible update!
            assert_eq!(observation.start_count, 1);
            // Non-allowlisted side-effect counter is not copied across swaps
            assert_eq!(
                observation.states.get("non_allowlisted_side_effect"),
                Some(&ComponentFieldValue::Int(0))
            );
        }
        other => panic!("expected compatible swap, got {other:?}"),
    }

    // Resume quest normally after swap
    let obs_q = live.dispatch_live("ContinueQuest", &[]).unwrap();
    assert_eq!(
        obs_q.states.get("quest_stage"),
        Some(&ComponentFieldValue::Str("completed".into()))
    );

    // Incompatible schema edit: change `player_x` type `int` -> `str`
    let incomp_src = game_src("crimson", "var player_x str = \"3\"");
    let mut cand_bad = BTreeMap::new();
    cand_bad.insert("src/front/app.at".into(), incomp_src.clone());
    assert!(matches!(
        live.begin_candidate_preview(&cand_bad, &project.asset_files, false)
            .unwrap(),
        CompatibilityDecision::Incompatible { .. }
    ));

    let cs_bad = make_modify_changeset(&project, incomp_src, "game-incomp");
    let gate = live
        .accept_preview_at_frame_boundary(&mut project, &cs_bad, None)
        .unwrap();
    match gate {
        LiveAcceptOutcome::NeedsResetConfirmation {
            changed_fields,
            reset_scope,
            ..
        } => {
            assert_eq!(changed_fields[0].field, "player_x");
            assert_eq!(changed_fields[0].old_type, "int");
            assert_eq!(changed_fields[0].new_type, "str");
            assert!(!reset_scope.is_empty());
        }
        other => panic!("expected reset prompt, got {other:?}"),
    }

    // Reject/cancel -> keeps running old compatible session untouched!
    live.cancel_pending_preview();
    let still_old = live.observe().unwrap();
    assert_eq!(
        still_old.states.get("quest_stage"),
        Some(&ComponentFieldValue::Str("completed".into()))
    );
    assert_eq!(still_old.start_count, 1);

    // Explicit user confirmation -> executes clean Stop/Run restart
    let reset_obs = live
        .confirm_explicit_reset(&mut project, &cs_bad, None, true)
        .unwrap();
    assert_eq!(
        reset_obs.states.get("player_x"),
        Some(&ComponentFieldValue::Str("3".into()))
    );
    assert_eq!(
        reset_obs.states.get("quest_stage"),
        Some(&ComponentFieldValue::Str("idle".into()))
    );
    assert_eq!(reset_obs.start_count, 2);

    live.close();
    assert_eq!(registry.snapshot().active_sessions, 0);
}

#[test]
fn v_live_race() {
    let mut mgr = AssetGenerationManager::new("proj-race");

    // Seed initial texture generation 1 and acquire an in-flight frame pin holding it
    let g0 = mgr.request_replacement("tower_albedo");
    assert_eq!(
        mgr.complete_replacement("proj-race", "tower_albedo", g0, valid_png_with_tag(b"gen0"),),
        AssetCompletionOutcome::Activated {
            generation: g0,
            sha256: mgr
                .active_generation("tower_albedo")
                .unwrap()
                .sha256
                .clone(),
            retired_count: 0,
        }
    );
    let pin0 = mgr.acquire_frame_pin("tower_albedo").unwrap();

    // Request A then B concurrently; B finishes first!
    let gen_a = mgr.request_replacement("tower_albedo");
    let gen_b = mgr.request_replacement("tower_albedo");
    assert!(gen_b > gen_a);

    let act_b = mgr.complete_replacement(
        "proj-race",
        "tower_albedo",
        gen_b,
        valid_png_with_tag(b"genB"),
    );
    let sha_b = match act_b {
        AssetCompletionOutcome::Activated {
            generation,
            sha256,
            retired_count,
        } => {
            assert_eq!(generation, gen_b);
            assert_eq!(retired_count, 1, "gen0 stays alive while frame pin0 held");
            sha256
        }
        other => panic!("expected B activated, got {other:?}"),
    };

    // Late arrival A MUST be discarded cleanly; B remains active
    assert_eq!(
        mgr.complete_replacement(
            "proj-race",
            "tower_albedo",
            gen_a,
            valid_png_with_tag(b"genA"),
        ),
        AssetCompletionOutcome::DiscardedStale {
            stale_gen: gen_a,
            active_gen: gen_b,
        }
    );
    assert_eq!(mgr.active_generation("tower_albedo").unwrap().sha256, sha_b);

    // Releasing frame pin on gen0 retires and drops gen0 deterministically
    mgr.release_frame_pin(pin0);
    assert_eq!(mgr.retired_generations().len(), 0);

    // Corrupt texture C fails cleanly leaving valid B displayed (zero black frame)
    let gen_c = mgr.request_replacement("tower_albedo");
    assert_eq!(
        mgr.complete_replacement("proj-race", "tower_albedo", gen_c, b"corrupt".to_vec()),
        AssetCompletionOutcome::RejectedCorruptKeepPrevious {
            attempted_gen: gen_c,
            kept_gen: Some(gen_b),
            zero_black_frame: true,
        }
    );
    assert_eq!(
        mgr.active_generation("tower_albedo").unwrap().generation,
        gen_b
    );

    // Closing releases all active/retired assets & rejects any post-close arrivals
    let gen_late = mgr.request_replacement("tower_albedo");
    mgr.close();
    let snap = mgr.snapshot();
    assert_eq!(snap.active_assets, 0);
    assert_eq!(snap.retired_assets, 0);
    assert_eq!(snap.pending_tasks, 0);
    assert_eq!(
        mgr.complete_replacement(
            "proj-race",
            "tower_albedo",
            gen_late,
            valid_png_with_tag(b"after_close"),
        ),
        AssetCompletionOutcome::DiscardedClosed
    );
    assert_eq!(mgr.snapshot().active_assets, 0);
}

#[test]
fn v_live_fault() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("live_fault");
    let mut project = write_project(&dir, &app_src("blue"));
    let registry = OwnerRegistry::default();
    let allowlist = PreservationAllowlist::default_app_and_game();

    let mut live =
        LiveEditSession::open(&project, allowlist.clone(), registry.clone(), false).unwrap();
    live.dispatch_live("AppendA", &[]).unwrap();

    // 1. Prepare failure keeps running live session responsive
    let mut cand = BTreeMap::new();
    cand.insert("src/front/app.at".into(), app_src("green"));
    assert!(matches!(
        live.begin_candidate_preview(&cand, &project.asset_files, true),
        Err(LiveError::PrepareFailed(_))
    ));
    let after_prep = live.dispatch_live("AppendB", &[]).unwrap();
    assert_eq!(
        after_prep.states.get("input_text"),
        Some(&ComponentFieldValue::Str("甲乙".into()))
    );

    // 2. Write fault before commit keeps previous live session intact & recovers cleanly
    live.begin_candidate_preview(&cand, &project.asset_files, false)
        .unwrap();
    let cs_fault = make_modify_changeset(&project, app_src("green"), "fault-before-swap");
    let res_fault = live.accept_preview_at_frame_boundary(
        &mut project,
        &cs_fault,
        Some(PublishFault::FailAtFile(0)),
    );
    assert!(res_fault.is_err());
    let still_blue = live.observe().unwrap();
    assert_eq!(
        still_blue.states.get("color"),
        Some(&ComponentFieldValue::Str("blue".into()))
    );
    assert_eq!(
        still_blue.states.get("input_text"),
        Some(&ComponentFieldValue::Str("甲乙".into()))
    );
    live.close();
    drop(project);

    ForgeProject::recover(&dir).unwrap();
    let mut proj_rec = ForgeProject::open(&dir).unwrap();

    // 3. Clean commit + post-commit reopen recovery
    let mut live_rec =
        LiveEditSession::open(&proj_rec, allowlist.clone(), registry.clone(), false).unwrap();
    live_rec.dispatch_live("AppendA", &[]).unwrap();
    live_rec
        .begin_candidate_preview(&cand, &proj_rec.asset_files, false)
        .unwrap();
    let cs_ok = make_modify_changeset(&proj_rec, app_src("green"), "clean-green");
    let swapped = live_rec
        .accept_preview_at_frame_boundary(&mut proj_rec, &cs_ok, None)
        .unwrap();
    assert!(matches!(swapped, LiveAcceptOutcome::Swapped { .. }));
    live_rec.close();
    drop(proj_rec);

    let reopened = ForgeProject::open(&dir).unwrap();
    assert!(reopened.source_files["src/front/app.at"].contains("var color str = \"green\""));

    // 4. 20-round open / compatible switch / dispatch / close lifecycle stability check
    for round in 0..20 {
        let round_dir = tmp.path().join(format!("round_{round}"));
        let mut rproj = write_project(&round_dir, &game_src("slate", "var player_x int = 3"));
        let mut rlive =
            LiveEditSession::open(&rproj, allowlist.clone(), registry.clone(), true).unwrap();
        rlive.dispatch_live("SetupMission", &[]).unwrap();

        let next_src = game_src(&format!("tint_{round}"), "var player_x int = 3");
        let mut rcand = BTreeMap::new();
        rcand.insert("src/front/app.at".into(), next_src.clone());
        rlive
            .begin_candidate_preview(&rcand, &rproj.asset_files, false)
            .unwrap();
        let rcs = make_modify_changeset(&rproj, next_src, &format!("round-{round}"));
        match rlive
            .accept_preview_at_frame_boundary(&mut rproj, &rcs, None)
            .unwrap()
        {
            LiveAcceptOutcome::Swapped { observation, .. } => {
                assert_eq!(
                    observation.start_count, 1,
                    "no duplicate Start in round {round}"
                );
                assert_eq!(
                    observation.handler_counts.get("SetupMission").copied(),
                    Some(1),
                    "no duplicate SetupMission in round {round}"
                );
            }
            other => panic!("round {round} unexpected outcome: {other:?}"),
        }
        rlive.close();
    }

    let snap = registry.snapshot();
    assert_eq!(
        snap.active_sessions, 0,
        "zero leaked sessions across 20 rounds"
    );
    assert_eq!(
        snap.active_staging_dirs, 0,
        "zero leaked staging dirs across 20 rounds"
    );
    assert_eq!(snap.total_runs, snap.total_stops);
}
