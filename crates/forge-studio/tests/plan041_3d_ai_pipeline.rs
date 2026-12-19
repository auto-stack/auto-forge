use agp::host::iced_surface::SurfaceUi;
use forge_agent::protocol::{ContextSnapshot, Proposal, ProposalFilePatch, TargetScope};
use forge_agent::{ProviderReply, RealHttpProvider, ReplayProvider, ReplayStep};
use forge_app::{InteractionMode, PrototypeKind, TemplateRegistry};
use forge_project::{FileEditKind, ProjectRevision};
use forge_runtime::{
    Atmosphere3dPreset, Collectible3dDef, Collectible3dKind, ForgeGameplay3dDoc,
    ProjectProfileKind, DEFAULT_GAMEPLAY3D_REL,
};
use forge_studio::launcher::LauncherMsg;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{StudioCliArgs, StudioCompositor, StudioScriptAction, StudioShell};
use iced_wgpu::core::mouse;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

fn run_on_big_stack<F: FnOnce() + Send + 'static>(name: &str, f: F) {
    std::thread::Builder::new()
        .name(name.into())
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
        width: 1280,
        height: 720,
    }
}

fn assert_png_rich(label: &str, png_bytes: &[u8], min_distinct_rgb: usize) {
    let img = image::load_from_memory(png_bytes)
        .unwrap_or_else(|e| panic!("{label}: invalid PNG: {e}"))
        .to_rgba8();
    let (w, h) = img.dimensions();
    assert!(w >= 640 && h >= 480, "{label}: tiny PNG {w}x{h}");
    let mut colors = HashSet::new();
    for px in img.pixels().step_by(31) {
        colors.insert([px[0], px[1], px[2]]);
    }
    assert!(
        colors.len() >= min_distinct_rgb,
        "{label}: PNG lacked visual variety ({} < {min_distinct_rgb})",
        colors.len()
    );
}

fn save_screenshot_if_requested(name: &str, png: &[u8]) {
    if let Ok(dir) = std::env::var("AUTOFORGE_SAVE_SCREENSHOTS_DIR") {
        let out_dir = PathBuf::from(dir);
        let _ = fs::create_dir_all(&out_dir);
        fs::write(out_dir.join(name), png).unwrap();
    }
}

#[test]
fn v_3d_system_prompt_and_template_registry_compat() {
    let reg = TemplateRegistry::with_builtins();

    assert_eq!(
        TemplateRegistry::default_id_for(PrototypeKind::Game3D),
        "game-3d-home-mit"
    );
    let legacy = reg.verify_template("game-3d-home-mit").unwrap();
    assert_eq!(legacy.kind, PrototypeKind::Game3D);

    assert_eq!(
        TemplateRegistry::launcher_default_id_for(PrototypeKind::Game3D),
        "game-3d-adventure-mit"
    );
    let starter = reg.verify_template("game-3d-adventure-mit").unwrap();
    assert_eq!(starter.kind, PrototypeKind::Game3D);
    assert!(starter.files.contains_key("src/front/app.at"));
    assert!(starter.assets.contains_key(DEFAULT_GAMEPLAY3D_REL));

    let mut game3d_files = BTreeMap::new();
    game3d_files.insert(
        "src/front/app.at".into(),
        starter.files.get("src/front/app.at").cloned().unwrap(),
    );
    let ctx = ContextSnapshot::build(
        "demo-3d",
        ProjectRevision {
            project_id: "demo-3d".into(),
            seq: 1,
            files: BTreeMap::new(),
            assets: BTreeMap::new(),
            schema_id: "1".into(),
        },
        "req-3d",
        "src/front/app.at",
        None,
        TargetScope::EmptyBaseline {
            project_kind: "game-3d".into(),
        },
        &game3d_files,
        Vec::new(),
        Vec::new(),
    );
    let prompt = RealHttpProvider::build_system_prompt_for(&ctx);
    assert!(prompt.contains("view-3d"));
    assert!(prompt.contains("camera3d"));
    assert!(prompt.contains("hemisphereLight"));
    assert!(prompt.contains("directionalLight"));
    assert!(prompt.contains("pointLight"));
    assert!(prompt.contains("primitive3d"));
    assert!(prompt.contains("assets/gameplay/default.gameplay3d.json"));
}

#[test]
fn v_launcher_3d_chinese_prompt_repair_trial_and_ai_bar_hot_reload() {
    run_on_big_stack(
        "v_launcher_3d_chinese_prompt_repair_trial_and_ai_bar_hot_reload",
        || {
            let tmp = TempDir::new().unwrap();
            let home = tmp.path().join("studio_home");

            let saw_diag_in_launcher = Arc::new(AtomicBool::new(false));
            let diag_flag = Arc::clone(&saw_diag_in_launcher);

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
                            new_content: "node Broken3D {\n    view-3d {\n        camera3d cam { eye: (0.0, 5.0, 12.0) target: (0.0, 0.0, 0.0) fov: }\n".into(),
                        }],
                        assets: Vec::new(),
                        explanation: "Broken 3D syntax attempt 0".into(),
                        requested_tools: Vec::new(),
                        requested_grants: Vec::new(),
                    }))
                })),
                ReplayStep::Dynamic(Box::new(move |job_id, ctx, _cancel| {
                    if !ctx.diagnostics.is_empty() {
                        diag_flag.store(true, Ordering::SeqCst);
                    }
                    let orig = ctx
                        .authorized_files
                        .get("src/front/app.at")
                        .cloned()
                        .unwrap();
                    let customized = orig
                        .replace("Untitled 3D Game", "黄昏天空灯塔3D冒险遗迹")
                        .replace("color: (1.0, 0.80, 0.54)", "color: (1.0, 0.72, 0.42)");
                    let mut gp = ForgeGameplay3dDoc::skybeacon_preset();
                    gp.title = "黄昏天空灯塔3D冒险遗迹".into();
                    gp.atmosphere = Atmosphere3dPreset::Dusk;
                    let gp_json = serde_json::to_string_pretty(&gp).unwrap();
                    Ok(ProviderReply::Proposed(Proposal {
                        job_id: job_id.to_string(),
                        base_revision: ctx.base_revision.clone(),
                        context_hash: ctx.context_hash.clone(),
                        scope: ctx.scope.clone(),
                        edits: vec![
                            ProposalFilePatch {
                                rel_path: "src/front/app.at".into(),
                                kind: FileEditKind::Modify,
                                new_content: customized,
                            },
                            ProposalFilePatch {
                                rel_path: DEFAULT_GAMEPLAY3D_REL.into(),
                                kind: FileEditKind::Modify,
                                new_content: gp_json,
                            },
                        ],
                        assets: Vec::new(),
                        explanation: "Generated Dusk SkyBeacon Ruins 3D world".into(),
                        requested_tools: Vec::new(),
                        requested_grants: Vec::new(),
                    }))
                })),
            ]));

            let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
            let mut shell = StudioShell::open_from_args(&launcher_args(home.clone())).unwrap();
            shell.provider_override = Some(Arc::clone(&launcher_provider) as Arc<_>);

            shell
                .launcher_ui
                .update(LauncherMsg::SelectKind(PrototypeKind::Game3D));
            shell.launcher_ui.update(LauncherMsg::PromptChanged(
                "做一个黄昏天空灯塔3D冒险遗迹".into(),
            ));
            let slug = shell.launcher_ui.sanitized_project_slug();
            assert!(slug.starts_with("game3d_") && slug != "game3d_starter");
            assert!(shell
                .launcher_ui
                .derived_display_title()
                .contains("黄昏天空灯塔"));

            shell.launcher_ui.update(LauncherMsg::CreatePrototype);
            shell.process_pending_commands(&mut comp);
            shell.wait_launcher_jobs_for_test(Duration::from_secs(10));

            assert!(saw_diag_in_launcher.load(Ordering::SeqCst));
            assert_eq!(launcher_provider.recorded_prompts.lock().unwrap().len(), 2);
            let trial = shell.launcher_ui.trial.as_ref().expect("3D trial ready");
            assert_eq!(trial.kind, PrototypeKind::Game3D);
            assert!(
                trial.observation_summary.contains("primitives")
                    && trial.observation_summary.contains("crystals")
                    && trial.observation_summary.contains("Dusk"),
                "unexpected 3D summary: {}",
                trial.observation_summary
            );

            comp.render_launcher_frame(&mut shell.launcher_ui, &[], mouse::Cursor::Unavailable);
            let (png_trial, _, _) = comp.capture_png_and_stats().unwrap();
            assert_png_rich("01_launcher_3d_trial_card", &png_trial, 20);
            save_screenshot_if_requested("01_launcher_3d_trial_card.png", &png_trial);

            shell.launcher_ui.update(LauncherMsg::TrialInteract);
            shell.process_pending_commands(&mut comp);
            let trial_after = shell.launcher_ui.trial.as_ref().unwrap();
            assert_eq!(trial_after.interactions, 1);
            assert!(
                trial_after.observation_summary.contains("3D Scene live"),
                "unexpected interacted summary: {}",
                trial_after.observation_summary
            );

            shell.launcher_ui.update(LauncherMsg::TrialAccept);
            shell.process_pending_commands(&mut comp);
            assert!(!shell.is_launcher());

            let rt = shell.runtime.as_mut().unwrap();
            assert_eq!(rt.session.live.profile, ProjectProfileKind::View3d);
            assert_eq!(rt.session.dispatcher.mode, InteractionMode::Create);
            let project_root = rt.session.project.roots.root.clone();
            assert!(project_root.join("src/front/app.at").is_file());
            assert!(project_root.join(DEFAULT_GAMEPLAY3D_REL).is_file());

            comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
            let (png_opened, _, _) = comp.capture_png_and_stats().unwrap();
            assert_png_rich("02_studio_3d_opened", &png_opened, 35);
            save_screenshot_if_requested("02_studio_3d_opened.png", &png_opened);

            // Studio AI Bar incremental 3D edit: Night sky + 7th pillar + 4th crystal
            let studio_provider = Arc::new(ReplayProvider::new(vec![ReplayStep::Dynamic(
                Box::new(|job_id, ctx, _cancel| {
                    let main_src = ctx
                        .authorized_files
                        .get("src/front/app.at")
                        .cloned()
                        .unwrap();
                    let extra_pillar = r#"        primitive3d north_arch_pillar {
            kind: "cylinder"
            radius_top: 0.48
            radius_bottom: 0.72
            height: 3.2
            position: (-3.4, 1.6, -4.4)
            scale: (1.0, 1.0, 1.0)
            color: (0.42, 0.78, 0.96)
            pickable: true
        }
    }
}
"#;
                    let patched_main = main_src
                        .replace("    }\n}\n", extra_pillar)
                        .replace("    }\r\n}\r\n", extra_pillar);
                    let mut gp = ctx
                        .authorized_files
                        .get(DEFAULT_GAMEPLAY3D_REL)
                        .and_then(|s| serde_json::from_str::<ForgeGameplay3dDoc>(s).ok())
                        .unwrap_or_else(ForgeGameplay3dDoc::skybeacon_preset);
                    gp.atmosphere = Atmosphere3dPreset::Night;
                    gp.collectibles.push(Collectible3dDef {
                        id: "crystal_north".into(),
                        kind: Collectible3dKind::EnergyOrb,
                        pos: [-2.6, 0.7, -3.6],
                        radius: 1.2,
                        points: 500,
                    });
                    let gp_json = serde_json::to_string_pretty(&gp).unwrap();
                    Ok(ProviderReply::Proposed(Proposal {
                        job_id: job_id.to_string(),
                        base_revision: ctx.base_revision.clone(),
                        context_hash: ctx.context_hash.clone(),
                        scope: ctx.scope.clone(),
                        edits: vec![
                            ProposalFilePatch {
                                rel_path: "src/front/app.at".into(),
                                kind: FileEditKind::Modify,
                                new_content: patched_main,
                            },
                            ProposalFilePatch {
                                rel_path: DEFAULT_GAMEPLAY3D_REL.into(),
                                kind: FileEditKind::Modify,
                                new_content: gp_json,
                            },
                        ],
                        assets: Vec::new(),
                        explanation: "Switched to Night sky and added north pillar + 4th crystal"
                            .into(),
                        requested_tools: Vec::new(),
                        requested_grants: Vec::new(),
                    }))
                }),
            )]));

            rt.set_provider_override(studio_provider);
            rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
                .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AiPromptChanged(
                "把天空改成星夜模式并新增第4颗圣光水晶和石柱".into(),
            ))
            .unwrap();
            rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();
            assert!(rt.authoring.scope_modal.is_some());
            rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
                .unwrap();
            rt.wait_background_jobs(Duration::from_secs(10));
            assert!(
                rt.authoring.pending_proposal.is_some(),
                "expected pending AI Bar proposal; status={}",
                rt.authoring.ai_status
            );
            rt.handle_overlay_msg(StudioOverlayMsg::AcceptAiProposal)
                .unwrap();

            assert_eq!(rt.gameplay3d_studio.doc.collectibles.len(), 4);
            assert_eq!(rt.play_3d_atmosphere, Some(Atmosphere3dPreset::Night));
            assert!(fs::read_to_string(project_root.join("src/front/app.at"))
                .unwrap()
                .contains("north_arch_pillar"));

            comp.execute_workspace_script_step(0, &StudioScriptAction::HostEscape, rt)
                .unwrap();
            assert!(!rt.overlay_drawn());
            comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
            let (png_after_ai, _, _) = comp.capture_png_and_stats().unwrap();
            assert_png_rich("03_studio_3d_after_ai_bar_edit", &png_after_ai, 35);
            save_screenshot_if_requested("03_studio_3d_after_ai_bar_edit.png", &png_after_ai);

            // Enter Play mode and confirm live 4-crystal Night SkyBeacon state renders cleanly
            comp.execute_workspace_script_step(
                0,
                &StudioScriptAction::ClickOverlayButton {
                    id: "mode-play".into(),
                },
                rt,
            )
            .unwrap();
            assert_eq!(rt.session.dispatcher.mode, InteractionMode::Play);
            assert_eq!(
                rt.play_gameplay_3d.as_ref().unwrap().doc.collectibles.len(),
                4
            );
            comp.execute_workspace_script_step(
                1,
                &StudioScriptAction::StepPlay {
                    frames: 8,
                    keys: vec!["w".into()],
                    dt: 1.0 / 60.0,
                },
                rt,
            )
            .unwrap();

            comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
            let (png_play, _, _) = comp.capture_png_and_stats().unwrap();
            assert_png_rich("04_studio_3d_play_4_crystals", &png_play, 35);
            save_screenshot_if_requested("04_studio_3d_play_4_crystals.png", &png_play);

            shell.close();
        },
    );
}
