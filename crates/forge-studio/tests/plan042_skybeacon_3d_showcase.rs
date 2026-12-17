use agp::host::iced_surface::SurfaceUi;
use forge_app::{InteractionMode, PrototypeKind};
use forge_outputs::OutputBackend;
use forge_runtime::{Atmosphere3dPreset, ProjectProfileKind, DEFAULT_GAMEPLAY3D_REL};
use forge_studio::launcher::LauncherMsg;
use forge_studio::{StudioCliArgs, StudioCompositor, StudioScriptAction, StudioShell};
use iced_wgpu::core::mouse;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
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
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let status = Command::new("cargo")
        .current_dir(&workspace_root)
        .args(["build", "-p", "forge-player", "-j", "2"])
        .status()
        .expect("run cargo build -p forge-player");
    assert!(status.success(), "cargo build -p forge-player failed");
    assert!(
        candidate.is_file(),
        "forge-player.exe missing at {}",
        candidate.display()
    );
    candidate
}

fn assert_png_rich(label: &str, png_bytes: &[u8], min_distinct_rgb: usize) {
    let img = image::load_from_memory(png_bytes)
        .unwrap_or_else(|e| panic!("{label}: invalid PNG: {e}"))
        .to_rgba8();
    let (w, h) = img.dimensions();
    assert!(w >= 640 && h >= 480, "{label}: tiny PNG {w}x{h}");
    let mut colors = HashSet::new();
    for px in img.pixels().step_by(29) {
        colors.insert([px[0], px[1], px[2]]);
    }
    assert!(
        colors.len() >= min_distinct_rgb,
        "{label}: screenshot lacked variety: {} < {min_distinct_rgb}",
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

fn run_step(
    comp: &mut StudioCompositor,
    rt: &mut forge_studio::StudioRuntime,
    action: StudioScriptAction,
) {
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

fn assert_no_source_or_forge_leakage(dir: &Path) {
    for ent in fs::read_dir(dir).unwrap() {
        let ent = ent.unwrap();
        let p = ent.path();
        let name = ent.file_name().to_string_lossy().to_string();
        assert_ne!(name, ".forge", ".forge dir leaked at {}", p.display());
        if p.is_dir() {
            assert_no_source_or_forge_leakage(&p);
        } else {
            assert!(
                p.extension().and_then(|s| s.to_str()) != Some("rs"),
                ".rs source leaked at {}",
                p.display()
            );
        }
    }
}

#[test]
fn v_skybeacon_3d_e2e_launcher_studio_cjk_export_and_cold_victory() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("工作台 主目录");

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut shell = StudioShell::open_from_args(&launcher_args(home.clone())).unwrap();

        // 1) One-sentence Chinese 3D game prompt in Launcher -> offline production 3D starter
        shell
            .launcher_ui
            .update(LauncherMsg::SelectKind(PrototypeKind::Game3D));
        shell.launcher_ui.update(LauncherMsg::PromptChanged(
            "做一个黄昏浮空灯塔3D冒险游戏 SkyBeacon".into(),
        ));
        shell.launcher_ui.update(LauncherMsg::CreatePrototype);
        shell.process_pending_commands(&mut comp);
        shell.wait_launcher_jobs_for_test(Duration::from_secs(15));
        assert!(shell.launcher_ui.trial.is_some());

        shell.launcher_ui.update(LauncherMsg::TrialInteract);
        shell.process_pending_commands(&mut comp);
        assert_eq!(shell.launcher_ui.trial.as_ref().unwrap().interactions, 1);

        shell.launcher_ui.update(LauncherMsg::TrialAccept);
        shell.process_pending_commands(&mut comp);
        assert!(!shell.is_launcher());

        let rt = shell.runtime.as_mut().unwrap();
        assert_eq!(rt.session.live.profile, ProjectProfileKind::View3d);
        assert!(rt.gameplay3d_studio.has_persisted_doc);
        assert_eq!(
            rt.gameplay3d_studio.doc.atmosphere,
            Atmosphere3dPreset::Dusk
        );

        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_create, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01_skybeacon_studio_create", &png_create, 35);
        save_screenshot_if_requested("01_skybeacon_studio_create.png", &png_create);

        // 2) Tweak in 3D Gameplay & Atmosphere Studio modal + enter Studio Play briefly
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
                id: "open-gameplay3d-studio".into(),
            },
        );
        assert!(rt.gameplay3d_studio.modal_open);
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "gp3d-save".into(),
            },
        );
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-gameplay3d-studio".into(),
            },
        );

        run_step(
            &mut comp,
            rt,
            StudioScriptAction::SendKey {
                key: "F5".into(),
                ctrl: false,
            },
        );
        assert_eq!(rt.session.dispatcher.mode, InteractionMode::Play);
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::StepPlay {
                frames: 30,
                keys: vec!["w".into()],
                dt: 1.0 / 60.0,
            },
        );
        assert_eq!(rt.play_gameplay_3d.as_ref().unwrap().collected_ids.len(), 1);
        comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_studio_play, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02_skybeacon_studio_play", &png_studio_play, 35);
        save_screenshot_if_requested("02_skybeacon_studio_play.png", &png_studio_play);

        // Exit Play back to Create before export
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::SendKey {
                key: "F5".into(),
                ctrl: false,
            },
        );
        assert_eq!(rt.session.dispatcher.mode, InteractionMode::Create);

        // 3) Export standalone `skybeacon.exe` into CJK + space directory via Studio Export Modal
        let export_dir = tmp.path().join("导出 成品").join("SkyBeacon 浮空灯塔");
        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "export-bundle-toggle".into(),
            },
        );
        assert!(rt.export_modal.open);
        rt.export_modal.product_name = "skybeacon".into();
        rt.export_modal.backend = OutputBackend::Ac;
        rt.export_modal.output_dir = export_dir.to_string_lossy().into_owned();
        rt.export_modal.player_exe_override = Some(player_exe);
        rt.sync_surfaces();

        run_step(
            &mut comp,
            rt,
            StudioScriptAction::ClickOverlayButton {
                id: "export-build-btn".into(),
            },
        );
        rt.wait_background_jobs(Duration::from_secs(45));
        assert!(
            rt.export_modal.last_built_exe.is_some(),
            "SkyBeacon export failed: {:?}",
            rt.export_modal.last_error
        );
        assert!(
            rt.export_modal
                .last_verify_status
                .as_deref()
                .unwrap_or("")
                .contains("Self-check PASS"),
            "unexpected self-check status: {:?}",
            rt.export_modal.last_verify_status
        );

        let exe_path = export_dir.join("skybeacon.exe");
        assert!(exe_path.is_file());
        let manifest_path = export_dir.join("bundle-manifest.json");
        assert!(manifest_path.is_file());
        let bm: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        assert_eq!(bm["uses_av_fallback"].as_bool(), Some(false));
        assert!(
            bm["gameplay_3d"]["gameplay_path"].as_str() == Some(DEFAULT_GAMEPLAY3D_REL),
            "unexpected gameplay_3d manifest: {}",
            bm["gameplay_3d"]
        );
        let collider_count = bm["gameplay_3d"]["colliders"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0);
        assert!(
            collider_count >= 6,
            "expected >= 6 colliders, got {collider_count}"
        );
        assert_no_source_or_forge_leakage(&export_dir);

        // Close Studio completely before running standalone cold `.exe`
        shell.close();

        // 4) Cold run `--verify` from CJK+space dir with zero source repo args
        let verify_rep = tmp.path().join("verify_rep.json");
        let verify_out = Command::new(&exe_path)
            .current_dir(&export_dir)
            .args(["--verify", "--report", &verify_rep.to_string_lossy()])
            .output()
            .expect("run skybeacon.exe --verify");
        assert!(
            verify_out.status.success(),
            "skybeacon --verify failed: {}",
            String::from_utf8_lossy(&verify_out.stderr)
        );
        let verify_json: Value = serde_json::from_slice(&fs::read(&verify_rep).unwrap()).unwrap();
        assert_eq!(verify_json["passed"].as_bool(), Some(true));
        assert_eq!(verify_json["uses_av_fallback"].as_bool(), Some(false));
        assert!(verify_json["gameplay_summary"]
            .as_str()
            .unwrap_or("")
            .contains("Relics 0/3"));

        // 5) Cold run mid-play (`0-28:w` collects crystal_entry -> Relics 1/3, Score 250)
        let mid_png = tmp.path().join("03_cold_skybeacon_midrun.png");
        let mid_rep = tmp.path().join("mid_rep.json");
        let mid_out = Command::new(&exe_path)
            .current_dir(&export_dir)
            .args([
                "--smoke-frames",
                "32",
                "--width",
                "1280",
                "--height",
                "720",
                "--input-script",
                "0-28:w",
                "--smoke-out",
                &mid_png.to_string_lossy(),
                "--report",
                &mid_rep.to_string_lossy(),
            ])
            .output()
            .expect("run skybeacon.exe midrun");
        assert!(
            mid_out.status.success(),
            "skybeacon midrun failed: {}",
            String::from_utf8_lossy(&mid_out.stderr)
        );
        let mid_json: Value = serde_json::from_slice(&fs::read(&mid_rep).unwrap()).unwrap();
        let mid_hud = mid_json["gameplay_summary"].as_str().unwrap_or("");
        assert!(
            mid_hud.contains("Relics 1/3") && mid_hud.contains("Score 250"),
            "unexpected cold midrun HUD: {mid_hud}"
        );
        let mid_bytes = fs::read(&mid_png).unwrap();
        assert_png_rich("03_cold_skybeacon_midrun", &mid_bytes, 35);
        save_screenshot_if_requested("03_cold_skybeacon_midrun.png", &mid_bytes);

        // 6) Cold full playthrough to Victory: collect all 3 crystals + jump onto upper_terrace into Sky Beacon
        let win_script = "0-28:w,29-60:w,29-36:space,61-85:d,94-120:w,121-150:a,121-128:space";
        let win_png = tmp.path().join("04_cold_skybeacon_victory.png");
        let win_rep = tmp.path().join("win_rep.json");
        let win_out = Command::new(&exe_path)
            .current_dir(&export_dir)
            .args([
                "--smoke-frames",
                "160",
                "--width",
                "1280",
                "--height",
                "720",
                "--input-script",
                win_script,
                "--smoke-out",
                &win_png.to_string_lossy(),
                "--report",
                &win_rep.to_string_lossy(),
            ])
            .output()
            .expect("run skybeacon.exe victory");
        assert!(
            win_out.status.success(),
            "skybeacon victory failed: {}",
            String::from_utf8_lossy(&win_out.stderr)
        );
        let win_json: Value = serde_json::from_slice(&fs::read(&win_rep).unwrap()).unwrap();
        let win_hud = win_json["gameplay_summary"].as_str().unwrap_or("");
        assert!(
            win_hud.contains("Relics 3/3")
                && win_hud.contains("Score 1500")
                && win_hud.contains("VICTORY!"),
            "unexpected cold victory HUD: {win_hud}"
        );
        let win_bytes = fs::read(&win_png).unwrap();
        assert_png_rich("04_cold_skybeacon_victory", &win_bytes, 35);
        save_screenshot_if_requested("04_cold_skybeacon_victory.png", &win_bytes);

        // 7) Cold run pressing R after victory -> cleanly resets HP 3/3, Relics 0/3, Score 0
        let reset_script = format!("{win_script},166-168:r");
        let reset_png = tmp.path().join("05_cold_skybeacon_after_reset.png");
        let reset_rep = tmp.path().join("reset_rep.json");
        let reset_out = Command::new(&exe_path)
            .current_dir(&export_dir)
            .args([
                "--smoke-frames",
                "175",
                "--width",
                "1280",
                "--height",
                "720",
                "--input-script",
                &reset_script,
                "--smoke-out",
                &reset_png.to_string_lossy(),
                "--report",
                &reset_rep.to_string_lossy(),
            ])
            .output()
            .expect("run skybeacon.exe reset");
        assert!(
            reset_out.status.success(),
            "skybeacon reset failed: {}",
            String::from_utf8_lossy(&reset_out.stderr)
        );
        let reset_json: Value = serde_json::from_slice(&fs::read(&reset_rep).unwrap()).unwrap();
        let reset_hud = reset_json["gameplay_summary"].as_str().unwrap_or("");
        assert!(
            reset_hud.contains("HP 3/3")
                && reset_hud.contains("Relics 0/3")
                && reset_hud.contains("Score 0"),
            "unexpected cold reset HUD: {reset_hud}"
        );
        let reset_bytes = fs::read(&reset_png).unwrap();
        assert_png_rich("05_cold_skybeacon_after_reset", &reset_bytes, 35);
        save_screenshot_if_requested("05_cold_skybeacon_after_reset.png", &reset_bytes);
    });
}
