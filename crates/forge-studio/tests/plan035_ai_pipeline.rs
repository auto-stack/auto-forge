use agp::host::iced_surface::SurfaceUi;
use forge_agent::protocol::{ContextSnapshot, Proposal, ProposalFilePatch, TargetScope};
use forge_agent::provider::extract_json_object;
use forge_agent::{ProviderReply, RealHttpProvider, ReplayProvider, ReplayStep};
use forge_app::{InteractionMode, PrototypeCoordinator, PrototypeKind, TemplateRegistry};
use forge_project::{FileEditKind, ProjectRevision};
use forge_runtime::{
    AppDataStore, ProjectProfileKind, DEFAULT_APP_DATA_REL, DEFAULT_FX_DOC_REL, DEFAULT_TILEMAP_REL,
};
use forge_studio::launcher::LauncherMsg;
use forge_studio::settings::{load_settings, LauncherSettings};
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{StudioCliArgs, StudioCompositor, StudioScriptAction, StudioShell};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tempfile::TempDir;

fn run_on_big_stack<F>(name: &str, f: F)
where
    F: FnOnce() + Send + 'static,
{
    std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .expect("spawn test thread")
        .join()
        .expect("test thread panicked");
}

fn launcher_args(home: PathBuf) -> StudioCliArgs {
    StudioCliArgs {
        project: None,
        home: Some(home),
        smoke_frames: None,
        smoke_out: None,
        report: None,
        script: None,
        replay_provider: None,
        width: 1100,
        height: 700,
    }
}

#[test]
fn v_profile_aware_system_prompts_and_json_fences() {
    let mut app_files = BTreeMap::new();
    app_files.insert(
        "src/front/app.at".into(),
        "widget App {\n    view { col { text \"Hi\" } }\n}".into(),
    );
    let app_ctx = ContextSnapshot::build(
        "demo-app",
        ProjectRevision {
            project_id: "demo-app".into(),
            seq: 1,
            files: BTreeMap::new(),
            assets: BTreeMap::new(),
            schema_id: "1".into(),
        },
        "req-app",
        "src/front/app.at",
        None,
        TargetScope::EmptyBaseline {
            project_kind: "app".into(),
        },
        &app_files,
        Vec::new(),
        Vec::new(),
    );
    let app_prompt = RealHttpProvider::build_system_prompt_for(&app_ctx);
    assert!(app_prompt.contains("@list:add:"));
    assert!(app_prompt.contains("app_data.json"));
    assert!(app_prompt.contains("#{kv."));

    let mut game2d_files = BTreeMap::new();
    game2d_files.insert(
        "src/front/app.at".into(),
        "node Hero {\n    view-2d { shape2d hero { kind: quad position: (64.0, 96.0) size: (32.0, 32.0) } }\n}".into(),
    );
    let game2d_ctx = ContextSnapshot::build(
        "demo-2d",
        ProjectRevision {
            project_id: "demo-2d".into(),
            seq: 1,
            files: BTreeMap::new(),
            assets: BTreeMap::new(),
            schema_id: "1".into(),
        },
        "req-2d",
        "src/front/app.at",
        None,
        TargetScope::EmptyBaseline {
            project_kind: "game-2d".into(),
        },
        &game2d_files,
        Vec::new(),
        Vec::new(),
    );
    let game2d_prompt = RealHttpProvider::build_system_prompt_for(&game2d_ctx);
    assert!(game2d_prompt.contains("view-2d"));
    assert!(game2d_prompt.contains("assets/maps/default.tilemap.json"));
    assert!(game2d_prompt.contains("assets/fx/default.fx2d.json"));

    let fenced = "```json\n{\"explanation\":\"ok\",\"edits\":[]}\n```";
    let extracted = extract_json_object(fenced).expect("strip markdown fence");
    assert_eq!(extracted, "{\"explanation\":\"ok\",\"edits\":[]}");
}

#[test]
fn v_chinese_one_sentence_launcher_app_and_2d_generation() {
    run_on_big_stack(
        "v_chinese_one_sentence_launcher_app_and_2d_generation",
        || {
            let tmp = TempDir::new().unwrap();
            let home = tmp.path().join("studio_home");

            let mut comp = StudioCompositor::new(1100, 700, 1.0).unwrap();
            let mut shell = StudioShell::open_from_args(&launcher_args(home.clone())).unwrap();

            // 1) Toggle Prefer Remote AI setting in UI and verify persistence
            shell.launcher_ui.update(LauncherMsg::ToggleSettings);
            shell.launcher_ui.update(LauncherMsg::TogglePreferRemote);
            assert!(shell.launcher_ui.prefer_remote_provider);
            // Toggle back OFF so offline deterministic starter runs cleanly in CI without network
            shell.launcher_ui.update(LauncherMsg::TogglePreferRemote);
            shell.launcher_ui.update(LauncherMsg::SaveSettings);
            shell.process_pending_commands(&mut comp);
            let saved: LauncherSettings = load_settings(&home);
            assert!(!saved.prefer_remote_provider);

            // 2) Chinese App prompt without folder name -> preserves readable CJK title + distinct ASCII slug + App workbench assets
            let app_prompt = "做一个番茄钟待办清单桌面应用";
            shell
                .launcher_ui
                .update(LauncherMsg::SelectKind(PrototypeKind::App));
            shell
                .launcher_ui
                .update(LauncherMsg::PromptChanged(app_prompt.into()));
            let app_slug = shell.launcher_ui.sanitized_project_slug();
            assert!(app_slug.starts_with("app_") && app_slug != "app_starter");
            assert!(shell.launcher_ui.derived_display_title().contains("番茄钟"));

            shell.launcher_ui.update(LauncherMsg::CreatePrototype);
            shell.process_pending_commands(&mut comp);
            shell.wait_launcher_jobs_for_test(Duration::from_secs(10));
            assert!(shell.launcher_ui.trial.is_some());

            shell.launcher_ui.update(LauncherMsg::TrialInteract);
            shell.process_pending_commands(&mut comp);
            assert_eq!(shell.launcher_ui.trial.as_ref().unwrap().interactions, 1);

            shell.launcher_ui.update(LauncherMsg::TrialAccept);
            shell.process_pending_commands(&mut comp);
            assert!(!shell.is_launcher());

            let app_root = home.join("projects").join(&app_slug);
            assert!(app_root.join("src/front/app.at").is_file());
            assert!(app_root.join(DEFAULT_APP_DATA_REL).is_file());
            assert!(app_root.join("assets/logo.png").is_file());
            let app_data = AppDataStore::load_or_default(&app_root.join(DEFAULT_APP_DATA_REL));
            assert!(
                app_data
                    .list_items("todos")
                    .iter()
                    .any(|t| t.title.contains("专注") || t.title.contains("待办")),
                "expected seeded pomodoro todos, got {:?}",
                app_data.list_items("todos")
            );
            {
                let rt = shell.runtime.as_ref().unwrap();
                assert_eq!(rt.session.live.profile, ProjectProfileKind::UiWidget);
            }

            // 3) Return Home and generate a Chinese 2D dungeon adventure game
            shell.return_to_launcher(&mut comp);
            let game_prompt = "做一个像素风火把地牢2D冒险小游戏";
            shell
                .launcher_ui
                .update(LauncherMsg::SelectKind(PrototypeKind::Game2D));
            shell
                .launcher_ui
                .update(LauncherMsg::ProjectNameChanged(String::new()));
            shell
                .launcher_ui
                .update(LauncherMsg::PromptChanged(game_prompt.into()));
            let game_slug = shell.launcher_ui.sanitized_project_slug();
            assert!(game_slug.starts_with("game2d_") && game_slug != "game2d_starter");
            assert_ne!(game_slug, app_slug);
            assert!(shell.launcher_ui.derived_display_title().contains("地牢"));

            shell.launcher_ui.update(LauncherMsg::CreatePrototype);
            shell.process_pending_commands(&mut comp);
            shell.wait_launcher_jobs_for_test(Duration::from_secs(10));
            assert!(shell.launcher_ui.trial.is_some());

            shell.launcher_ui.update(LauncherMsg::TrialInteract);
            shell.process_pending_commands(&mut comp);
            assert_eq!(shell.launcher_ui.trial.as_ref().unwrap().interactions, 1);

            shell.launcher_ui.update(LauncherMsg::TrialAccept);
            shell.process_pending_commands(&mut comp);
            assert!(!shell.is_launcher());

            let game_root = home.join("projects").join(&game_slug);
            assert!(game_root.join("src/front/app.at").is_file());
            assert!(game_root.join("src/resources.at").is_file());
            assert!(game_root.join("src/target.at").is_file());
            assert!(game_root.join("assets/atlas.png").is_file());
            assert!(game_root.join(DEFAULT_TILEMAP_REL).is_file());
            assert!(game_root.join(DEFAULT_FX_DOC_REL).is_file());

            let rt = shell.runtime.as_mut().unwrap();
            assert_eq!(rt.session.live.profile, ProjectProfileKind::Scene2D);
            // Enter Play mode on the generated Scene2D starter and confirm Play2dWorld spins up cleanly
            comp.execute_workspace_script_step(
                0,
                &StudioScriptAction::ClickOverlayButton {
                    id: "mode-play".into(),
                },
                rt,
            )
            .unwrap();
            assert_eq!(rt.session.dispatcher.mode, InteractionMode::Play);
            assert!(rt.play_2d_world.is_some());

            shell.close();
        },
    );
}

#[test]
fn v_async_background_self_repair_recovers_first_attempt_compile_error() {
    run_on_big_stack(
        "v_async_background_self_repair_recovers_first_attempt_compile_error",
        || {
            let tmp = TempDir::new().unwrap();
            let home = tmp.path().join("studio_home");

            let saw_diag_in_launcher = Arc::new(AtomicBool::new(false));
            let flag1 = Arc::clone(&saw_diag_in_launcher);

            // Step 0 returns broken `.at` syntax (undeclared message / unclosed block).
            // Step 1 asserts `ctx.diagnostics` has the `ace-core` error and returns fixed App + app_data.json.
            let launcher_provider = Arc::new(ReplayProvider::new(vec![
                ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
                    Ok(ProviderReply::Proposed(Proposal {
                        job_id: job_id.to_string(),
                        base_revision: ctx.base_revision.clone(),
                        context_hash: ctx.context_hash.clone(),
                        scope: ctx.scope.clone(),
                        edits: vec![ProposalFilePatch {
                            rel_path: "src/front/app.at".into(),
                            kind: FileEditKind::Modify,
                            new_content: "widget App {\n    view { button \"Broken\" { onclick: .MissingMsg } }\n}".into(),
                        }],
                        assets: Vec::new(),
                        explanation: "Broken attempt 0".into(),
                        requested_tools: Vec::new(),
                        requested_grants: Vec::new(),
                    }))
                })),
                ReplayStep::Dynamic(Box::new(move |job_id, ctx, _cancel| {
                    if !ctx.diagnostics.is_empty() {
                        flag1.store(true, Ordering::SeqCst);
                    }
                    let fixed_at = ctx
                        .authorized_files
                        .get("src/front/app.at")
                        .cloned()
                        .unwrap()
                        .replace("Untitled App", "Repaired Planner");
                    Ok(ProviderReply::Proposed(Proposal {
                        job_id: job_id.to_string(),
                        base_revision: ctx.base_revision.clone(),
                        context_hash: ctx.context_hash.clone(),
                        scope: ctx.scope.clone(),
                        edits: vec![ProposalFilePatch {
                            rel_path: "src/front/app.at".into(),
                            kind: FileEditKind::Modify,
                            new_content: fixed_at,
                        }],
                        assets: Vec::new(),
                        explanation: "Repaired App on attempt 1".into(),
                        requested_tools: Vec::new(),
                        requested_grants: Vec::new(),
                    }))
                })),
            ]));

            let mut comp = StudioCompositor::new(1100, 700, 1.0).unwrap();
            let mut shell = StudioShell::open_from_args(&launcher_args(home.clone())).unwrap();
            shell.provider_override = Some(launcher_provider);

            shell
                .launcher_ui
                .update(LauncherMsg::SelectKind(PrototypeKind::App));
            shell
                .launcher_ui
                .update(LauncherMsg::ProjectNameChanged("repaired_planner".into()));
            shell.launcher_ui.update(LauncherMsg::PromptChanged(
                "Build a self-repaired planner".into(),
            ));
            shell.launcher_ui.update(LauncherMsg::CreatePrototype);
            shell.process_pending_commands(&mut comp);

            let mut saw_repair_stage = false;
            let deadline = Instant::now() + Duration::from_secs(10);
            while shell.launcher_jobs.has_active() && Instant::now() < deadline {
                shell.poll_background_jobs();
                if shell.launcher_ui.trial_stage.contains("Auto-repairing") {
                    saw_repair_stage = true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            shell.poll_background_jobs();
            assert!(
                saw_diag_in_launcher.load(Ordering::SeqCst),
                "expected attempt 1 to receive compiler diagnostics from attempt 0"
            );
            assert!(
                saw_repair_stage || shell.launcher_ui.trial.is_some(),
                "expected staged trial after background repair; status={}",
                shell.launcher_ui.status_message
            );
            assert!(shell.launcher_ui.trial.is_some());

            shell.launcher_ui.update(LauncherMsg::TrialAccept);
            shell.process_pending_commands(&mut comp);
            assert!(!shell.is_launcher());

            // Now verify Studio AI Bar async background self-repair ALSO recovers from broken attempt 0 + updates app_data.json!
            let saw_diag_in_studio = Arc::new(AtomicBool::new(false));
            let flag2 = Arc::clone(&saw_diag_in_studio);
            let studio_provider = Arc::new(ReplayProvider::new(vec![
                ReplayStep::Dynamic(Box::new(|job_id, ctx, _cancel| {
                    Ok(ProviderReply::Proposed(Proposal {
                        job_id: job_id.to_string(),
                        base_revision: ctx.base_revision.clone(),
                        context_hash: ctx.context_hash.clone(),
                        scope: ctx.scope.clone(),
                        edits: vec![ProposalFilePatch {
                            rel_path: "src/front/app.at".into(),
                            kind: FileEditKind::Modify,
                            new_content: "widget App {\n    view { text `Bad ${.undeclared}` }\n}"
                                .into(),
                        }],
                        assets: Vec::new(),
                        explanation: "Broken Studio attempt 0".into(),
                        requested_tools: Vec::new(),
                        requested_grants: Vec::new(),
                    }))
                })),
                ReplayStep::Dynamic(Box::new(move |job_id, ctx, _cancel| {
                    if !ctx.diagnostics.is_empty() {
                        flag2.store(true, Ordering::SeqCst);
                    }
                    let repaired_at = ctx
                        .authorized_files
                        .get("src/front/app.at")
                        .cloned()
                        .unwrap()
                        .replace("Repaired Planner", "Auto-Repaired Studio v2");
                    let mut store = AppDataStore::default();
                    store.add_list_item("todos", "Verify AI JSON reload", "Repair");
                    let app_json = serde_json::to_string_pretty(&store).unwrap();
                    Ok(ProviderReply::Proposed(Proposal {
                        job_id: job_id.to_string(),
                        base_revision: ctx.base_revision.clone(),
                        context_hash: ctx.context_hash.clone(),
                        scope: ctx.scope.clone(),
                        edits: vec![
                            ProposalFilePatch {
                                rel_path: "src/front/app.at".into(),
                                kind: FileEditKind::Modify,
                                new_content: repaired_at,
                            },
                            ProposalFilePatch {
                                rel_path: DEFAULT_APP_DATA_REL.into(),
                                kind: FileEditKind::Modify,
                                new_content: app_json,
                            },
                        ],
                        assets: Vec::new(),
                        explanation: "Recovered valid .at + updated app_data.json".into(),
                        requested_tools: Vec::new(),
                        requested_grants: Vec::new(),
                    }))
                })),
            ]));

            let rt = shell.runtime.as_mut().unwrap();
            rt.set_provider_override(studio_provider);
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AiPromptChanged(
                "Add verification task and rename title".into(),
            ))
            .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();
            assert!(rt.authoring.scope_modal.is_some());
            rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
                .unwrap();
            rt.wait_background_jobs(Duration::from_secs(10));

            assert!(
                saw_diag_in_studio.load(Ordering::SeqCst),
                "expected Studio background AI worker to feed attempt 0 compiler diagnostics into attempt 1"
            );
            assert!(
                rt.authoring.pending_proposal.is_some(),
                "expected PreviewReady pending proposal after Studio self-repair; ai_status={}",
                rt.authoring.ai_status
            );

            rt.handle_overlay_msg(StudioOverlayMsg::AcceptAiProposal)
                .unwrap();
            assert!(
                rt.app_data
                    .list_items("todos")
                    .iter()
                    .any(|it| it.title == "Verify AI JSON reload"),
                "expected accepted AI patch to reload app_data.json into StudioRuntime"
            );

            shell.close();
        },
    );
}

#[test]
fn v_optional_live_llm_one_sentence_smoke() {
    if std::env::var("AUTOFORGE_RUN_LIVE_LLM_TEST").ok().as_deref() != Some("1") {
        return;
    }
    run_on_big_stack("v_optional_live_llm_one_sentence_smoke", || {
        let provider = RealHttpProvider::from_env_or_arkcli()
            .expect("AUTOFORGE_RUN_LIVE_LLM_TEST=1 requires live env or ~/.arkcli/config.yaml");
        let tmp = TempDir::new().unwrap();
        let ws = tmp.path().join("live_ws");
        fs::create_dir_all(&ws).unwrap();

        let req = forge_app::CreationRequest {
            request_id: "live-smoke-app-035".into(),
            kind: PrototypeKind::App,
            prompt_draft: "做一个简洁的个人专注待办桌面应用，标题叫 FocusBuddy".into(),
            target_root: ws.join("focus_buddy"),
            authorized_workspace_root: ws.clone(),
            template_id: TemplateRegistry::launcher_default_id_for(PrototypeKind::App).into(),
        };
        let mut coord = PrototypeCoordinator::default();
        let cancel = forge_agent::CancelToken::new();
        let prep = coord.prepare_prototype_async(&req, &cancel).unwrap();

        let mut stages = Vec::new();
        let reply = PrototypeCoordinator::run_offthread_propose_with_repair(
            &prep,
            &provider,
            &cancel,
            &mut |stage, _, _| stages.push(stage),
        )
        .expect("live LLM call + offthread repair succeeded");

        let cand = coord
            .submit_prototype_from_reply(&req, reply, &provider, &cancel)
            .expect("live LLM output verified and observed in PreviewSession");

        let src = cand
            .candidate_files
            .get("src/front/app.at")
            .expect("generated src/front/app.at");
        assert!(src.contains("widget "));
        println!(
            "LIVE LLM SMOKE PASS: stages={} len={} title={:?}",
            stages.len(),
            src.len(),
            cand.initial_observation.states.get("title")
        );
    });
}
