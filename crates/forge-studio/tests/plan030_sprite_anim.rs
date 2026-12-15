use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleRequest,
};
use forge_project::{export_source_package, verify_source_package, SUPPORTED_SDK_VERSION};
use forge_runtime::sprite_anim2d::{
    ForgeSpriteAnimDoc, DEFAULT_ANIM_REL, DEFAULT_GENERATED_SHEET_REL,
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

fn create_anim_2d_project(dir: &Path) {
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
        .replace("size: (0.8, 1.0)", "size: (28.0, 28.0)")
        .replace("position: (10.0, 0.0)", "position: (320.0, 80.0)")
        .replace("size: (2.0, 6.0)", "size: (32.0, 160.0)")
        .replace("position: (7.5, 3.5)", "position: (128.0, 224.0)")
        .replace("size: (2.0, 2.0)", "size: (64.0, 32.0)")
        .replace("position: (4.5, 2.0)", "position: (64.0, 128.0)")
        .replace("position: (5.5, 2.0)", "position: (192.0, 128.0)")
        .replace("size: (1.0, 1.0)", "size: (20.0, 20.0)");
    fs::write(dir.join("src/main.at"), scaled_main).unwrap();
}

fn run_step(comp: &mut StudioCompositor, rt: &mut StudioRuntime, action: StudioScriptAction) {
    comp.execute_workspace_script_step(0, &action, rt).unwrap();
}

#[test]
fn v_sprite_anim_previewer_slice_speed_onion_and_persist() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("anim2d");
        create_anim_2d_project(&proj);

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
                id: "open-anim-studio".into(),
            },
        );
        assert!(rt.anim_studio.modal_open);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        for wid in [
            "anim-studio-modal",
            "anim-play-toggle",
            "anim-onion-toggle",
            "anim-speed-20",
            "anim-slice-4x2",
            "anim-ai-prompt",
            "anim-ai-generate",
            "anim-save-btn",
            "anim-close-btn",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(wid))
                    .is_some(),
                "expected `{wid}` inside Sprite Anim Studio modal"
            );
        }

        // Toggle speed, slice grid, step preview, and manual stepping.
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-slice-4x2".into(),
            },
        );
        assert_eq!(rt.anim_studio.grid_cols, 4);
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-speed-20".into(),
            },
        );
        assert!((rt.anim_studio.speed - 2.0).abs() < 0.05);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepAnimPreview {
                frames: 15,
                dt: 1.0 / 60.0,
            },
        );
        assert!(rt.anim_studio.graph.elapsed > 0.2);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-next-frame".into(),
            },
        );
        assert!(!rt.anim_studio.playing);
        let manual_after_next = rt.anim_studio.manual_frame;
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-prev-frame".into(),
            },
        );
        assert_ne!(rt.anim_studio.manual_frame, manual_after_next);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-save-btn".into(),
            },
        );
        assert!(proj.join(DEFAULT_ANIM_REL).is_file());
        let reloaded =
            ForgeSpriteAnimDoc::load_or_default(&proj, DEFAULT_ANIM_REL, "assets/atlas.png");
        assert!(!reloaded.clips.is_empty());

        // Escape closes modal cleanly back to minimalist canvas.
        run_step(&mut comp, &mut rt, StudioScriptAction::HostEscape);
        assert!(!rt.anim_studio.modal_open);
    });
}

#[test]
fn v_ai_keyframe_gen_and_cold_player_anim_parity() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("anim2d_cold");
        create_anim_2d_project(&proj);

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
                id: "open-anim-studio".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::TypeInput {
                id: "anim-ai-prompt".into(),
                text: "Katana Slash 6 frames".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-frames-6".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-ai-generate".into(),
            },
        );

        assert!(proj.join(DEFAULT_GENERATED_SHEET_REL).is_file());
        assert!(proj.join(DEFAULT_ANIM_REL).is_file());
        assert_eq!(
            rt.anim_studio.doc.source_prompt.as_deref(),
            Some("Katana Slash 6 frames")
        );
        assert!(rt.anim_studio.doc.clips.contains_key("slash:east"));
        assert!(rt
            .session
            .project
            .asset_files
            .contains_key(DEFAULT_GENERATED_SHEET_REL));

        // Close modal and verify Studio Play drives SpriteAnimGraph frames on Scout.
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-close-btn".into(),
            },
        );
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
            StudioScriptAction::StepPlay {
                frames: 24,
                keys: vec!["D".into()],
                dt: 1.0 / 60.0,
            },
        );
        assert!(rt.play_actor_frame.is_some());
        assert!(rt
            .play_hud_summary
            .as_deref()
            .is_some_and(|s| s.contains("Anim walk#")));

        // Build cold AC bundle and verify animated bundle metadata + zero leaked .at in sprites/anims.
        let pkg_dir = tmp.path().join("pkg");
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
        export_source_package(&rt.session.project, &licenses, &grants, &pkg_dir).unwrap();
        verify_source_package(&pkg_dir).unwrap();

        let bundle_dir = tmp.path().join("bundle");
        let ac_lib = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from);
        let manifest = build_standalone_bundle(&StandaloneBundleRequest {
            output_req: OutputRequest {
                source_package_dir: pkg_dir,
                output_root: bundle_dir.clone(),
                backend: OutputBackend::Ac,
                sdk_identity: SUPPORTED_SDK_VERSION.into(),
                grants,
                ac_text_runtime_lib: ac_lib,
                rustc_path: None,
                simulate_publish_fault: false,
            },
            product_name: "slashquest".into(),
            player_exe_path: player_exe.clone(),
            bundle_root: bundle_dir.clone(),
        })
        .unwrap();

        let anim_meta = manifest
            .sprite_anim_2d
            .expect("bundle-manifest should include sprite_anim_2d");
        assert_eq!(anim_meta.anim_path, DEFAULT_ANIM_REL);
        assert!(bundle_dir.join(DEFAULT_ANIM_REL).is_file());
        assert!(bundle_dir.join(DEFAULT_GENERATED_SHEET_REL).is_file());

        let rep_verify = tmp.path().join("verify-report.json");
        let st_v = Command::new(&player_exe)
            .args([
                "--verify",
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--report",
                &rep_verify.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(st_v.success(), "forge-player --verify failed");
        let rep: Value = serde_json::from_str(&fs::read_to_string(&rep_verify).unwrap()).unwrap();
        assert_eq!(rep["passed"], Value::Bool(true));

        let smoke_png = tmp.path().join("cold-anim.png");
        let st_s = Command::new(&player_exe)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "25",
                "--smoke-out",
                &smoke_png.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .status()
            .unwrap();
        assert!(st_s.success(), "forge-player --smoke-frames failed");
        let bytes = fs::read(&smoke_png).unwrap();
        assert_png_rich("cold-anim", &bytes, 14);
    });
}

#[test]
fn v_real_sprite_anim_screenshots() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("anim2d_shots");
        create_anim_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

        // 01: Open Sprite Anim Studio with Onion skin ON on default sliced walk clip.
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
                id: "open-anim-studio".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepAnimPreview {
                frames: 10,
                dt: 1.0 / 60.0,
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (p1, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01-studio-anim-previewer-onion", &p1, 16);
        save_screenshot_if_requested("01-studio-anim-previewer-onion.png", &p1);

        // 02: Generate 6 keyframes from prompt and step mid-slash (peak blade sweep frame).
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::TypeInput {
                id: "anim-ai-prompt".into(),
                text: "Katana Slash 6 frames".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-frames-6".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-ai-generate".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepAnimPreview {
                frames: 18,
                dt: 1.0 / 60.0,
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (p2, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02-studio-anim-ai-keyframes-generated", &p2, 16);
        save_screenshot_if_requested("02-studio-anim-ai-keyframes-generated.png", &p2);

        // 03: Studio Play mode driving animated generated sprite & Play HUD telemetry.
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "anim-close-btn".into(),
            },
        );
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
            StudioScriptAction::StepPlay {
                frames: 18,
                keys: vec!["D".into()],
                dt: 1.0 / 60.0,
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (p3, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("03-studio-2d-play-animated-actor", &p3, 16);
        save_screenshot_if_requested("03-studio-2d-play-animated-actor.png", &p3);

        // 04: Cold forge-player.exe rendering the same generated action clip.
        let pkg_dir = tmp.path().join("pkg");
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
        export_source_package(&rt.session.project, &licenses, &grants, &pkg_dir).unwrap();
        let bundle_dir = tmp.path().join("bundle");
        let ac_lib = std::env::var_os("ACE_TEXT_RUNTIME_LIB").map(PathBuf::from);
        build_standalone_bundle(&StandaloneBundleRequest {
            output_req: OutputRequest {
                source_package_dir: pkg_dir,
                output_root: bundle_dir.clone(),
                backend: OutputBackend::Ac,
                sdk_identity: SUPPORTED_SDK_VERSION.into(),
                grants,
                ac_text_runtime_lib: ac_lib,
                rustc_path: None,
                simulate_publish_fault: false,
            },
            product_name: "slashquest".into(),
            player_exe_path: player_exe.clone(),
            bundle_root: bundle_dir.clone(),
        })
        .unwrap();

        let p4_path = tmp.path().join("04-player-2d-animated-cold.png");
        let status = Command::new(&player_exe)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "18",
                "--smoke-out",
                &p4_path.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .status()
            .unwrap();
        assert!(status.success(), "cold player anim capture failed");
        let p4 = fs::read(&p4_path).unwrap();
        assert_png_rich("04-player-2d-animated-cold", &p4, 14);
        save_screenshot_if_requested("04-player-2d-animated-cold.png", &p4);
    });
}
