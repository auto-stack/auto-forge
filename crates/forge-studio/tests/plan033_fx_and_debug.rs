use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{export_source_package, verify_source_package, SUPPORTED_SDK_VERSION};
use forge_runtime::fx_input_audio::{
    format_action_bindings, load_audio_map_or_default, load_fx_doc_or_default,
    load_input_map_or_default, Fx2dPresetKind, DEFAULT_AUDIO_MAP_REL, DEFAULT_FX_DOC_REL,
    DEFAULT_INPUT_MAP_REL,
};
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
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

fn create_fx_2d_project(dir: &Path) {
    let fix = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/plan003/topdown-2d");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::copy(fix.join("src/resources.at"), dir.join("src/resources.at")).unwrap();
    fs::copy(fix.join("src/target.at"), dir.join("src/target.at")).unwrap();
    fs::copy(fix.join("assets/atlas.png"), dir.join("assets/atlas.png")).unwrap();

    let main_src = fs::read_to_string(fix.join("src/main.at")).unwrap();
    let scaled_main = main_src
        .replace("position: (8.0, 0.0)", "position: (128.0, 80.0)")
        .replace("size: (12.0, 8.0)", "size: (256.0, 160.0)")
        .replace("position: (5.0, 0.0)", "position: (48.0, 48.0)")
        .replace("size: (0.8, 1.0)", "size: (36.0, 36.0)")
        .replace("position: (10.0, 0.0)", "position: (320.0, 80.0)")
        .replace("size: (2.0, 6.0)", "size: (32.0, 160.0)")
        .replace("position: (7.5, 3.5)", "position: (128.0, 224.0)")
        .replace("size: (2.0, 2.0)", "size: (64.0, 32.0)")
        .replace("position: (4.5, 2.0)", "position: (64.0, 128.0)")
        .replace("position: (5.5, 2.0)", "position: (192.0, 128.0)")
        .replace("size: (1.0, 1.0)", "size: (24.0, 24.0)");
    fs::write(dir.join("src/main.at"), scaled_main).unwrap();
}

fn run_step(comp: &mut StudioCompositor, rt: &mut StudioRuntime, action: StudioScriptAction) {
    comp.execute_workspace_script_step(0, &action, rt).unwrap();
}

fn export_cold_bundle(
    rt: &StudioRuntime,
    pkg_dir: &Path,
    bundle_dir: &Path,
    player_exe: &Path,
) -> StandaloneBundleManifest {
    let mut licenses = BTreeMap::new();
    for rel in rt.session.project.asset_files.keys() {
        licenses.insert(
            rel.clone(),
            ("CC0-1.0".to_string(), "studio-project".to_string()),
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
        product_name: "fxquest".to_string(),
        player_exe_path: player_exe.to_path_buf(),
        bundle_root: bundle_dir.to_path_buf(),
    })
    .unwrap()
}

#[test]
fn v_fx_and_lighting_studio_edits_and_persists() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("fx_edit");
        create_fx_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "studio-studios-toggle".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "open-fx-studio".into(),
            },
        );
        assert!(rt.fx_studio.fx_modal_open);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        for wid in [
            "fx-studio-modal",
            "fx-preset-fireflies",
            "fx-preset-rain",
            "fx-preset-snow",
            "fx-tod-midnight",
            "fx-tod-dusk",
            "fx-toggle-ambient",
            "fx-add-light",
            "fx-step-preview",
            "fx-save",
            "close-fx-studio",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(wid))
                    .is_some(),
                "expected `{wid}` inside FX & Lighting Studio modal"
            );
        }

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-preset-rain".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-tod-dusk".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-add-light".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-step-preview".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "fx-save".into(),
            },
        );

        assert_eq!(rt.fx_studio.fx_doc.preset, Fx2dPresetKind::Rain);
        assert!((rt.fx_studio.fx_doc.time_of_day - 0.78).abs() < 0.02);
        assert_eq!(rt.fx_studio.fx_doc.lights.len(), 3);
        assert!(
            rt.fx_studio
                .emitter
                .as_ref()
                .map(|e| e.active_count())
                .unwrap_or(0)
                > 0,
            "rain emitter should spawn particles"
        );
        assert!(proj.join(DEFAULT_FX_DOC_REL).is_file());
        let disk_fx = load_fx_doc_or_default(&proj);
        assert_eq!(disk_fx.preset, Fx2dPresetKind::Rain);
        assert_eq!(disk_fx.lights.len(), 3);

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("fx_lighting_studio", &png, 30);
        save_screenshot_if_requested("01_fx_lighting_studio.png", &png);
    });
}

#[test]
fn v_inputmap_audio_rebind_and_play_sfx_with_debug_overlay() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("input_debug_edit");
        create_fx_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "studio-studios-toggle".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "open-input-studio".into(),
            },
        );
        assert!(rt.fx_studio.input_modal_open);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "input-action-jump".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::TypeInput {
                id: "input-rebind-text".into(),
                text: "KeyJ".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "input-apply-rebind".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "audio-test-jump".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "input-save".into(),
            },
        );

        assert!(format_action_bindings(&rt.fx_studio.input_doc, "jump").contains("KeyJ"));
        assert!(proj.join(DEFAULT_INPUT_MAP_REL).is_file());
        assert!(proj.join(DEFAULT_AUDIO_MAP_REL).is_file());
        assert!(proj.join("assets/audio/jump.wav").is_file());
        let disk_input = load_input_map_or_default(&proj);
        assert!(format_action_bindings(&disk_input, "jump").contains("KeyJ"));
        let disk_audio = load_audio_map_or_default(&proj);
        assert!(disk_audio.find_event("jump").is_some());

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_modal, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("inputmap_audio_studio", &png_modal, 30);
        save_screenshot_if_requested("02_inputmap_audio_studio.png", &png_modal);

        // Close modal, paint solid wall tiles, persist Fireflies FX, enter Play and press F3
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-input-studio".into(),
            },
        );
        rt.tilemap.selected_terrain = 2; // solid wall terrain
        rt.tilemap.selected_tile_id = 4;
        for cx in 3..=5 {
            run_step(
                &mut comp,
                &mut rt,
                StudioScriptAction::PaintTileCell { cx, cy: 3 },
            );
        }
        rt.fx_studio.set_preset(Fx2dPresetKind::Fireflies);
        rt.fx_studio.set_time_of_day(0.78);
        rt.fx_studio.save_fx(&proj).unwrap();

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "mode-play".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SendKey {
                key: "F3".into(),
                ctrl: false,
            },
        );
        assert!(rt.play_debug.enabled, "F3 should enable Play Debug Overlay");

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 16,
                keys: vec!["d".into(), "j".into()],
                dt: 1.0 / 60.0,
            },
        );
        assert!(
            rt.play_debug.recent_events.iter().any(|e| e == "sfx:jump"),
            "rebound KeyJ should trigger jump SFX event during Play: {:?}",
            rt.play_debug.recent_events
        );
        assert!(rt.play_debug.active_particles > 0);
        assert!(!rt.play_debug.collider_boxes.is_empty());

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png_play, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("play_debug_overlay", &png_play, 26);
        save_screenshot_if_requested("03_play_debug_overlay.png", &png_play);
    });
}

#[test]
fn v_standalone_bundle_cold_player_fx_and_debug_parity() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("fx_bundle_proj");
        create_fx_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

        // Paint solid tiles so debug wireframes show tile colliders in cold player
        rt.tilemap.selected_terrain = 2;
        rt.tilemap.selected_tile_id = 4;
        for cx in 2..=5 {
            run_step(
                &mut comp,
                &mut rt,
                StudioScriptAction::PaintTileCell { cx, cy: 3 },
            );
        }
        rt.tilemap.save_all(&proj).unwrap();
        if let Ok(bytes) = fs::read(proj.join("assets/tilemaps/level01.tilemap.json")) {
            rt.session
                .project
                .asset_files
                .insert("assets/tilemaps/level01.tilemap.json".to_string(), bytes);
        }
        if let Ok(bytes) = fs::read(proj.join("assets/tilesets/default.tileset.json")) {
            rt.session
                .project
                .asset_files
                .insert("assets/tilesets/default.tileset.json".to_string(), bytes);
        }

        rt.fx_studio.set_preset(Fx2dPresetKind::Fireflies);
        rt.fx_studio.set_time_of_day(0.76);
        rt.fx_studio.save_fx(&proj).unwrap();
        rt.fx_studio.rebind_selected_action("KeyJ");
        rt.fx_studio.save_input_and_audio(&proj).unwrap();
        rt.sync_surfaces();
        // Sync project asset map before export
        for rel in [
            DEFAULT_FX_DOC_REL,
            DEFAULT_INPUT_MAP_REL,
            DEFAULT_AUDIO_MAP_REL,
            "assets/audio/jump.wav",
            "assets/audio/interact.wav",
            "assets/audio/footstep.wav",
            "assets/audio/hit.wav",
        ] {
            if let Ok(bytes) = fs::read(proj.join(rel)) {
                rt.session
                    .project
                    .asset_files
                    .insert(rel.to_string(), bytes);
            }
        }

        let pkg_dir = tmp.path().join("pkg");
        let bundle_dir = tmp.path().join("bundle");
        let manifest = export_cold_bundle(&rt, &pkg_dir, &bundle_dir, &player_exe);
        let fx_cfg = manifest.fx_config.expect("bundle must carry fx_config");
        assert!(fx_cfg.fx_path.is_some());
        assert!(fx_cfg.inputmap_path.is_some());
        assert!(fx_cfg.audio_map_path.is_some());

        let smoke_png = tmp.path().join("cold_fx_debug.png");
        let smoke_rep = tmp.path().join("cold_fx_debug_rep.json");
        let exe_path = bundle_dir.join(&manifest.exe_file);
        let out = Command::new(&exe_path)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "8",
                "--debug-overlay",
                "--smoke-out",
                &smoke_png.to_string_lossy(),
                "--report",
                &smoke_rep.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .expect("launch cold forge-player --debug-overlay");
        assert!(
            out.status.success(),
            "forge-player smoke failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let rep_json: Value = serde_json::from_slice(&fs::read(&smoke_rep).unwrap()).unwrap();
        assert_eq!(rep_json["passed"], true);
        let png = fs::read(&smoke_png).unwrap();
        assert_png_rich("cold_player_fx_debug", &png, 22);
        save_screenshot_if_requested("04_cold_player_fx_debug.png", &png);

        let verify = Command::new(&exe_path)
            .args(["--verify", "--bundle-dir", &bundle_dir.to_string_lossy()])
            .output()
            .expect("launch forge-player --verify");
        assert!(verify.status.success());
    });
}
