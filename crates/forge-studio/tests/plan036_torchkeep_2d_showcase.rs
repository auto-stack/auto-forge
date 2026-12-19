use agp::host::iced_surface::SurfaceUi;
use forge_agent::protocol::{Proposal, ProposalFilePatch};
use forge_agent::{ProviderReply, ReplayProvider, ReplayStep};
use forge_app::{InteractionMode, PrototypeKind};
use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{
    export_source_package, verify_source_package, FileEditKind, SUPPORTED_SDK_VERSION,
};
use forge_runtime::character_gear::{
    GearSlot, DEFAULT_CHAR_REL, DEFAULT_ITEM_REGISTRY_REL, DEFAULT_PAPERDOLL_ATLAS_REL,
};
use forge_runtime::fx_input_audio::{
    Fx2dPresetKind, DEFAULT_AUDIO_MAP_REL, DEFAULT_FX_DOC_REL, DEFAULT_INPUT_MAP_REL,
};
use forge_runtime::{
    load_gameplay2d_doc, CollectibleDef, CollectibleKind, ForgeGameplay2dDoc, Gameplay2dOutcome,
    Gameplay2dRuntime, ProjectProfileKind, DEFAULT_GAMEPLAY2D_REL, DEFAULT_TILEMAP_REL,
    DEFAULT_TILESET_REL,
};
use forge_studio::launcher::LauncherMsg;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{
    StudioCliArgs, StudioCompositor, StudioRuntime, StudioScriptAction, StudioShell,
};
use iced_wgpu::core::mouse;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

fn spawn_8mb<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

fn target_debug_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .join("target")
        })
        .join("debug")
}

fn ensure_player_exe() -> PathBuf {
    let candidate = target_debug_dir().join("forge-player.exe");
    if candidate.is_file() {
        return candidate;
    }
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let status = Command::new("cargo")
        .current_dir(&workspace_root)
        .args(["build", "-p", "forge-player"])
        .status()
        .expect("run cargo build -p forge-player");
    assert!(status.success(), "cargo build -p forge-player failed");
    assert!(candidate.is_file(), "forge-player.exe missing");
    candidate
}

fn assert_png_rich(label: &str, png_bytes: &[u8], min_distinct_rgb: usize) {
    let img = image::load_from_memory(png_bytes)
        .unwrap_or_else(|e| panic!("{label}: invalid PNG: {e}"))
        .to_rgba8();
    let (w, h) = img.dimensions();
    assert!(w >= 320 && h >= 240, "{label}: tiny PNG {w}x{h}");
    let mut colors = HashSet::new();
    for px in img.pixels().step_by(29) {
        colors.insert([px[0], px[1], px[2]]);
    }
    assert!(
        colors.len() >= min_distinct_rgb,
        "{label}: screenshot lacked variety: {} < {}",
        colors.len(),
        min_distinct_rgb
    );
}

fn save_screenshot_if_requested(name: &str, png: &[u8]) {
    if let Ok(dir) = std::env::var("AUTOFORGE_SAVE_SCREENSHOTS_DIR") {
        let out_dir = PathBuf::from(dir);
        let _ = fs::create_dir_all(&out_dir);
        fs::write(out_dir.join(name), png).unwrap();
    }
}

fn run_step(comp: &mut StudioCompositor, rt: &mut StudioRuntime, action: StudioScriptAction) {
    comp.execute_workspace_script_step(0, &action, rt).unwrap();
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

fn export_cold_bundle(
    rt: &StudioRuntime,
    pkg_dir: &Path,
    bundle_dir: &Path,
    player_exe: &Path,
    product_name: &str,
) -> StandaloneBundleManifest {
    let mut licenses = BTreeMap::new();
    for rel in rt.session.project.asset_files.keys() {
        licenses.insert(
            rel.clone(),
            ("MIT".to_string(), "torchkeep-showcase".to_string()),
        );
    }
    let grants = vec![
        "graphics".into(),
        "input".into(),
        "age.packages.v1".into(),
        "ac.runtime.text.v1".into(),
    ];
    export_source_package(&rt.session.project, &licenses, &grants, pkg_dir).unwrap();
    verify_source_package(pkg_dir).unwrap();
    let ac_lib = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from);
    build_standalone_bundle(&StandaloneBundleRequest {
        output_req: OutputRequest {
            source_package_dir: pkg_dir.to_path_buf(),
            output_root: bundle_dir.to_path_buf(),
            backend: OutputBackend::Ac,
            sdk_identity: SUPPORTED_SDK_VERSION.into(),
            grants,
            ac_text_runtime_lib: ac_lib,
            rustc_path: None,
            simulate_publish_fault: false,
        },
        product_name: product_name.to_string(),
        player_exe_path: player_exe.to_path_buf(),
        bundle_root: bundle_dir.to_path_buf(),
    })
    .unwrap()
}

#[test]
fn v_torchkeep_gameplay2d_rules_and_reset() {
    let mut gp = Gameplay2dRuntime::from_doc(ForgeGameplay2dDoc::torchkeep_preset());
    assert_eq!(gp.outcome, Gameplay2dOutcome::Playing);
    assert_eq!(gp.hp, 3);
    assert!(!gp.portal_unlocked());

    // Portal stays locked before collecting all relics
    let early = gp.step(0.016, [240.0, 160.0]);
    assert!(!early.won);
    assert_eq!(gp.outcome, Gameplay2dOutcome::Playing);

    // Collect coin, chest, key -> unlocks portal
    assert_eq!(gp.step(0.016, [112.0, 96.0]).picked_up, vec!["coin_1"]);
    assert_eq!(gp.step(0.016, [176.0, 96.0]).picked_up, vec!["chest_1"]);
    assert_eq!(gp.step(0.016, [176.0, 160.0]).picked_up, vec!["key_1"]);
    assert!(gp.portal_unlocked());

    // Hazard collision damages hero + triggers invulnerability window
    let hpos = gp.hazard_positions[0];
    let hit1 = gp.step(0.016, hpos);
    assert!(hit1.damaged);
    assert_eq!(gp.hp, 2);
    assert!(gp.invuln_secs > 0.0);

    // Reach unlocked exit portal -> Victory (+500 bonus)
    let win = gp.step(0.016, [240.0, 160.0]);
    assert!(win.won);
    assert_eq!(gp.outcome, Gameplay2dOutcome::Victory);
    assert_eq!(gp.score, 100 + 250 + 150 + 500);

    // Reset restores initial state cleanly
    gp.reset();
    assert_eq!(gp.outcome, Gameplay2dOutcome::Playing);
    assert_eq!(gp.hp, 3);
    assert_eq!(gp.score, 0);
    assert!(gp.collected_ids.is_empty());
}

#[test]
fn v_torchkeep_e2e_prompt_studio_export_and_cold_victory() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("studio_home");

        // 1) One-sentence Chinese Prompt -> Launcher creates TorchKeep Game2D project
        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&launcher_args(home.clone())).unwrap();
        shell
            .launcher_ui
            .update(LauncherMsg::SelectKind(PrototypeKind::Game2D));
        shell.launcher_ui.update(LauncherMsg::PromptChanged(
            "做一个像素风地牢寻宝2D小游戏 TorchKeep，收集金币宝箱钥匙后到达出口传送门".into(),
        ));
        let slug = shell.launcher_ui.sanitized_project_slug();
        assert!(
            !slug.is_empty() && slug.contains("torchkeep"),
            "unexpected slug: {slug}"
        );

        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(10));
        assert!(shell.launcher_ui.trial.is_some());

        shell.launcher_ui.update(LauncherMsg::TrialInteract);
        shell.process_pending_commands(&mut comp);
        shell.launcher_ui.update(LauncherMsg::TrialAccept);
        shell.process_pending_commands(&mut comp);
        assert!(!shell.is_launcher());

        let proj_dir = home.join("projects").join(&slug);
        assert!(
            proj_dir.join(DEFAULT_GAMEPLAY2D_REL).is_file(),
            "Game2D template must seed gameplay2d.json"
        );

        let rt = shell.runtime.as_mut().unwrap();
        assert_eq!(rt.session.live.profile, ProjectProfileKind::Scene2D);
        assert!(
            rt.gameplay_doc.is_some(),
            "StudioRuntime must load gameplay_doc for TorchKeep"
        );

        // 2) Studio authoring iterations: TileMap accent floor, Wardrobe blade gear, FX torch lighting
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "mode-edit".into(),
            },
        );
        rt.tilemap.selected_terrain = 1; // passable mossy dungeon floor accent
        rt.tilemap.selected_tile_id = 1;
        for cx in 2..=7 {
            run_step(
                &mut comp,
                rt,
                StudioScriptAction::PaintTileCell { cx, cy: 4 },
            );
        }
        rt.tilemap.save_all(&proj_dir).unwrap();

        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "studio-studios-toggle".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "open-wardrobe-studio".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-slot-mainhand".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::TypeInput {
                id: "gear-gen-prompt".into(),
                text: "Torchkeeper Blade".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-generate".into(),
            },
        );
        assert!(rt
            .char_studio
            .char_doc
            .equipped
            .contains_key(&GearSlot::MainHand));
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gear-save".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-wardrobe-studio".into(),
            },
        );

        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "open-fx-studio".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-preset-fireflies".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-tod-dusk".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-add-light".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-step-preview".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-save".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-fx-studio".into(),
            },
        );
        assert_eq!(rt.fx_studio.fx_doc.preset, Fx2dPresetKind::Fireflies);

        // 3) AI Bar live tuning: add a 4th dungeon relic (Healing Potion) along hero's path & update objective
        let gp_provider = Arc::new(ReplayProvider::new(vec![ReplayStep::Dynamic(Box::new(
            |job_id, ctx, _cancel| {
                let mut doc = ForgeGameplay2dDoc::torchkeep_preset();
                doc.objective = "Collect all 4 dungeon relics and reach Exit Portal".into();
                doc.collectibles.push(CollectibleDef {
                    id: "potion_1".into(),
                    kind: CollectibleKind::Potion,
                    pos: [144.0, 96.0],
                    radius: 12.0,
                    points: 100,
                });
                let new_json = serde_json::to_string_pretty(&doc).unwrap();
                Ok(ProviderReply::Proposed(Proposal {
                    job_id: job_id.to_string(),
                    base_revision: ctx.base_revision.clone(),
                    context_hash: ctx.context_hash.clone(),
                    scope: ctx.scope.clone(),
                    edits: vec![ProposalFilePatch {
                        rel_path: DEFAULT_GAMEPLAY2D_REL.into(),
                        kind: FileEditKind::Modify,
                        new_content: new_json,
                    }],
                    assets: Vec::new(),
                    explanation: "Add Potion relic and update TorchKeep objective".into(),
                    requested_tools: Vec::new(),
                    requested_grants: Vec::new(),
                }))
            },
        ))]));
        rt.set_provider_override(gp_provider);
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleAiBar)
            .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AiPromptChanged(
            "在金币与宝箱之间增加一瓶治疗药水，共4件遗物后开启传送门".into(),
        ))
        .unwrap();
        rt.handle_overlay_msg(StudioOverlayMsg::AskAi).unwrap();
        assert!(rt.authoring.scope_modal.is_some());
        rt.handle_overlay_msg(StudioOverlayMsg::ConfirmScope)
            .unwrap();
        rt.wait_background_jobs(Duration::from_secs(10));
        assert!(
            rt.authoring.pending_proposal.is_some(),
            "AI Bar proposal expected; status={}",
            rt.authoring.ai_status
        );
        rt.handle_overlay_msg(StudioOverlayMsg::AcceptAiProposal)
            .unwrap();
        assert_eq!(
            rt.gameplay_doc.as_ref().unwrap().collectibles.len(),
            4,
            "AI Bar proposal should add 4th potion collectible into StudioRuntime"
        );
        let reloaded = load_gameplay2d_doc(&proj_dir).unwrap();
        assert_eq!(reloaded.collectibles.len(), 4);

        // Return to an unobstructed view after the explicit AI edit.
        run_step(&mut comp, rt, StudioScriptAction::HostEscape);
        assert!(!rt.overlay_drawn());
        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_edit, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01_studio_torchkeep_edit", &png_edit, 30);
        save_screenshot_if_requested("01_studio_torchkeep_edit.png", &png_edit);

        // 4) Studio Play mode: collect all 4 relics & enter unlocked portal -> Victory -> R restart
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "mode-play".into(),
            },
        );
        assert_eq!(rt.session.dispatcher.mode, InteractionMode::Play);
        assert!(rt.play_gameplay.is_some());

        // Move right (+X) 42 frames: (64,96) -> (176,96) picking coin_1, potion_1, chest_1
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::StepPlay {
                frames: 42,
                keys: vec!["d".into()],
                dt: 1.0 / 60.0,
            },
        );
        // Move up (+Y) 24 frames: (176,96) -> (176,160) picking key_1 (unlocks exit portal)
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::StepPlay {
                frames: 24,
                keys: vec!["w".into()],
                dt: 1.0 / 60.0,
            },
        );
        // Move right (+X) 28 frames: (176,160) -> (240+,160) entering exit_portal
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::StepPlay {
                frames: 28,
                keys: vec!["d".into()],
                dt: 1.0 / 60.0,
            },
        );
        {
            let gp = rt.play_gameplay.as_ref().unwrap();
            assert_eq!(gp.outcome, Gameplay2dOutcome::Victory);
            assert_eq!(gp.collected_ids.len(), 4);
            assert_eq!(gp.score, 1100);
            assert!(rt
                .play_hud_summary
                .as_deref()
                .unwrap_or("")
                .contains("VICTORY"));
        }
        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_studio_win, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02_studio_torchkeep_play_victory", &png_studio_win, 30);
        save_screenshot_if_requested("02_studio_torchkeep_play_victory.png", &png_studio_win);

        // Press R -> reset score/collectibles/hero pos back to active play
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::StepPlay {
                frames: 1,
                keys: vec!["r".into()],
                dt: 1.0 / 60.0,
            },
        );
        {
            let gp = rt.play_gameplay.as_ref().unwrap();
            assert_eq!(gp.outcome, Gameplay2dOutcome::Playing);
            assert_eq!(gp.score, 0);
            assert!(gp.collected_ids.is_empty());
        }

        // Exit Play & sync all Studio assets into project map before cold bundle export
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "mode-create".into(),
            },
        );
        for rel in [
            DEFAULT_TILEMAP_REL,
            DEFAULT_TILESET_REL,
            DEFAULT_CHAR_REL,
            DEFAULT_ITEM_REGISTRY_REL,
            DEFAULT_PAPERDOLL_ATLAS_REL,
            DEFAULT_FX_DOC_REL,
            DEFAULT_INPUT_MAP_REL,
            DEFAULT_AUDIO_MAP_REL,
            DEFAULT_GAMEPLAY2D_REL,
        ] {
            let p = proj_dir.join(rel);
            if p.is_file() {
                if let Ok(bytes) = fs::read(&p) {
                    rt.session
                        .project
                        .asset_files
                        .insert(rel.to_string(), bytes);
                }
            }
        }

        // 5) Export standalone torchkeep.exe bundle & verify cold execution
        let pkg_dir = tmp.path().join("torchkeep_pkg");
        let bundle_dir = tmp.path().join("torchkeep_bundle");
        let manifest = export_cold_bundle(rt, &pkg_dir, &bundle_dir, &player_exe, "torchkeep");
        assert!(
            manifest.gameplay_2d.is_some(),
            "bundle-manifest.json must carry gameplay_2d"
        );
        assert!(
            manifest.tilemap_2d.is_some()
                && manifest.character_2d.is_some()
                && manifest.fx_config.is_some(),
            "TorchKeep bundle must retain tilemap, character wardrobe, and fx assets"
        );
        let exe_path = bundle_dir.join(&manifest.exe_file);
        assert!(exe_path.is_file());

        // --verify smoke check
        let verify_out = Command::new(&exe_path)
            .args(["--verify", "--bundle-dir", &bundle_dir.to_string_lossy()])
            .output()
            .expect("launch torchkeep.exe --verify");
        assert!(
            verify_out.status.success(),
            "torchkeep --verify failed: {}",
            String::from_utf8_lossy(&verify_out.stderr)
        );

        // Cold mid-play (move right 28 frames -> picks coin_1 & potion_1, score=200)
        let mid_png = tmp.path().join("cold_mid.png");
        let mid_rep = tmp.path().join("cold_mid.json");
        let mid_out = Command::new(&exe_path)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "30",
                "--input-script",
                "0-28:d",
                "--smoke-out",
                &mid_png.to_string_lossy(),
                "--report",
                &mid_rep.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch torchkeep.exe mid-play");
        assert!(
            mid_out.status.success(),
            "torchkeep mid-play failed: {}",
            String::from_utf8_lossy(&mid_out.stderr)
        );
        let mid_json: Value = serde_json::from_slice(&fs::read(&mid_rep).unwrap()).unwrap();
        let mid_gp = mid_json["gameplay_summary"].as_str().unwrap_or("");
        assert!(
            mid_gp.contains("TorchKeep")
                && mid_gp.contains("Relics 2/4")
                && !mid_gp.contains("VICTORY"),
            "unexpected cold mid-play gameplay_summary: {mid_gp}"
        );
        let mid_bytes = fs::read(&mid_png).unwrap();
        assert_png_rich("03_player_torchkeep_midplay", &mid_bytes, 24);
        save_screenshot_if_requested("03_player_torchkeep_midplay.png", &mid_bytes);

        // Cold full playthrough to Victory
        let win_png = tmp.path().join("cold_win.png");
        let win_rep = tmp.path().join("cold_win.json");
        let win_out = Command::new(&exe_path)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "105",
                "--input-script",
                "0-41:d,42-65:w,66-96:d",
                "--smoke-out",
                &win_png.to_string_lossy(),
                "--report",
                &win_rep.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch torchkeep.exe victory");
        assert!(
            win_out.status.success(),
            "torchkeep victory failed: {}",
            String::from_utf8_lossy(&win_out.stderr)
        );
        let win_json: Value = serde_json::from_slice(&fs::read(&win_rep).unwrap()).unwrap();
        let win_gp = win_json["gameplay_summary"].as_str().unwrap_or("");
        assert!(
            win_gp.contains("VICTORY")
                && win_gp.contains("Relics 4/4")
                && win_gp.contains("Score 1100"),
            "unexpected cold victory gameplay_summary: {win_gp}"
        );
        let win_bytes = fs::read(&win_png).unwrap();
        assert_png_rich("04_player_torchkeep_victory", &win_bytes, 24);
        save_screenshot_if_requested("04_player_torchkeep_victory.png", &win_bytes);

        shell.close();
    });
}
