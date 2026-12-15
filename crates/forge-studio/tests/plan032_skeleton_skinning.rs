use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleManifest,
    StandaloneBundleRequest,
};
use forge_project::{export_source_package, verify_source_package, SUPPORTED_SDK_VERSION};
use forge_runtime::rig_skinning::{DEFAULT_BAKED_RIG_SHEET_REL, DEFAULT_RIG_REL};
use forge_runtime::sprite_anim2d::DEFAULT_ANIM_REL;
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

fn create_rig_2d_project(dir: &Path) {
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
        product_name: "rigquest".to_string(),
        player_exe_path: player_exe.to_path_buf(),
        bundle_root: bundle_dir.to_path_buf(),
    })
    .unwrap()
}

#[test]
fn v_rig_hierarchy_bone_gizmo_and_weight_painting() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("rig_edit");
        create_rig_2d_project(&proj);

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
                id: "open-rig-studio".into(),
            },
        );
        assert!(rt.rig_studio.modal_open);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        for wid in [
            "rig-studio-modal",
            "rig-bone-0",
            "rig-bone-5",
            "rig-bone-10",
            "rig-tool-pose",
            "rig-tool-weight",
            "rig-tool-ik",
            "rig-rot-inc",
            "rig-len-inc",
            "rig-paint-weight",
            "rig-ik-twobone",
            "rig-ik-fabrik",
            "rig-ik-ccd",
            "rig-record-key",
            "rig-bake-anim",
            "rig-save",
            "close-rig-studio",
        ] {
            assert!(
                comp.studio_surface
                    .widget_bounds(&rt.overlay_ui, Id::from(wid))
                    .is_some(),
                "expected `{wid}` inside Rig & Skinning Studio modal"
            );
        }

        // Edit bone 5 (UpperArmR): verify parent-child length link follows
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-bone-5".into(),
            },
        );
        let old_ang = rt.rig_studio.doc.skeleton.bones[5].local_angle_rad;
        let old_len = rt.rig_studio.doc.skeleton.bones[5].length;
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-rot-inc".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-len-inc".into(),
            },
        );
        assert!((rt.rig_studio.doc.skeleton.bones[5].local_angle_rad - old_ang).abs() > 0.1);
        assert!(rt.rig_studio.doc.skeleton.bones[5].length > old_len);
        assert!(
            (rt.rig_studio.doc.skeleton.bones[6].local_pos[0]
                - rt.rig_studio.doc.skeleton.bones[5].length)
                .abs()
                < 1e-3
        );

        // Paint skin weights on spine bone 1 & verify normalization
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-bone-1".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::PaintRigWeight { x: 0.0, y: 6.0 },
        );
        assert!(rt.rig_studio.show_weights);
        for v in &rt.rig_studio.doc.skin_mesh.vertices {
            let sum = v.weights[0] + v.weights[1];
            assert!((sum - 1.0).abs() < 1e-3, "unnormalized weights: {sum}");
        }

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-save".into(),
            },
        );
        assert!(rt.rig_studio.has_persisted_rig);
        assert!(proj.join(DEFAULT_RIG_REL).is_file());
    });
}

#[test]
fn v_ik_solvers_keyframe_bake_and_cold_player_parity() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("rig_ik");
        create_rig_2d_project(&proj);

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
                id: "open-rig-studio".into(),
            },
        );

        // TwoBone IK on Arm R
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-chain-arm-r".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-ik-twobone".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SetRigIkTarget { x: 15.0, y: 12.0 },
        );
        assert!(rt.rig_studio.last_ik_err_2d < 1.5);

        // Record pose -> Keyframe
        let keys_before = rt.rig_studio.doc.keyframes.len();
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-record-key".into(),
            },
        );
        assert_eq!(rt.rig_studio.doc.keyframes.len(), keys_before + 1);

        // FABRIK IK on 3-bone Spine+Arm chain
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-chain-spine-arm".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-ik-fabrik".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SetRigIkTarget { x: 14.0, y: 18.0 },
        );
        assert!(rt.rig_studio.last_ik_err_2d < 3.0);

        // CCD IK on Leg R + 3D IK solve check
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-chain-leg-r".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-ik-ccd".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SetRigIkTarget { x: 8.0, y: -18.0 },
        );
        assert!(rt.rig_studio.last_ik_err_2d < 3.0);

        // Bake back to Sprite Anim clip & spritesheet
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-bake-anim".into(),
            },
        );
        assert!(proj.join(DEFAULT_BAKED_RIG_SHEET_REL).is_file());
        assert!(proj.join(DEFAULT_ANIM_REL).is_file());
        assert_eq!(
            rt.anim_studio.doc.spritesheet_path,
            DEFAULT_BAKED_RIG_SHEET_REL
        );

        // Save rig, close modal, verify Studio Play
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-save".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-rig-studio".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 22,
                keys: vec!["d".into()],
                dt: 1.0 / 60.0,
            },
        );
        assert!(rt.play_actor_frame.is_some());
        let hud = rt.play_hud_summary.as_deref().unwrap_or("");
        assert!(hud.contains("Rig "), "expected Rig HUD tag, got `{hud}`");

        // Export standalone bundle and verify cold player parity
        let pkg_stage = tmp.path().join("pkg_stage");
        let bundle_dir = tmp.path().join("cold_bundle");
        let bm = export_cold_bundle(&rt, &pkg_stage, &bundle_dir, &player_exe);
        let r2d = bm.rig_2d.expect("bundle-manifest should carry rig_2d");
        assert_eq!(r2d.rig_path, DEFAULT_RIG_REL);
        assert!(bundle_dir.join(&r2d.rig_path).is_file());

        let exe = bundle_dir.join("rigquest.exe");
        let rep_verify = tmp.path().join("verify-report.json");
        let v_out = Command::new(&exe)
            .args([
                "--verify",
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--report",
                &rep_verify.to_string_lossy(),
            ])
            .output()
            .unwrap();
        assert!(
            v_out.status.success(),
            "cold --verify failed: {}",
            String::from_utf8_lossy(&v_out.stderr)
        );
        let rep: Value = serde_json::from_str(&fs::read_to_string(&rep_verify).unwrap()).unwrap();
        assert_eq!(rep["passed"], Value::Bool(true));

        let cold_png = tmp.path().join("cold_rig.png");
        let s_out = Command::new(&exe)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "18",
                "--smoke-out",
                &cold_png.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .output()
            .unwrap();
        assert!(
            s_out.status.success(),
            "cold --smoke-frames failed: {}",
            String::from_utf8_lossy(&s_out.stderr)
        );
        assert_png_rich("cold_player_rig", &fs::read(&cold_png).unwrap(), 14);
    });
}

#[test]
fn v_real_rig_skinning_and_ik_screenshots() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("rig_shots");
        create_rig_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

        // 01: Rig & Skinning Studio Pose + FABRIK Spine+Arm IK solved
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
                id: "open-rig-studio".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-chain-spine-arm".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-ik-fabrik".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SetRigIkTarget { x: 16.0, y: 17.0 },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-record-key".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-save".into(),
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (b1, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01-studio-rig-hierarchy-pose", &b1, 20);
        save_screenshot_if_requested("01-studio-rig-hierarchy-pose.png", &b1);

        // 02: Rig Weight Painting Heatmap
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-bone-5".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "rig-paint-weight".into(),
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (b2, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02-studio-rig-weight-heatmap", &b2, 20);
        save_screenshot_if_requested("02-studio-rig-weight-heatmap.png", &b2);

        // 03: Studio Play Mode with live deformed skinned rig
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "close-rig-studio".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 24,
                keys: vec!["d".into()],
                dt: 1.0 / 60.0,
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (b3, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("03-studio-play-skinned-rig", &b3, 14);
        save_screenshot_if_requested("03-studio-play-skinned-rig.png", &b3);

        // 04: Cold forge-player skinned rig rendering parity
        let pkg_stage = tmp.path().join("pkg_stage_shots");
        let bundle_dir = tmp.path().join("bundle_shots");
        export_cold_bundle(&rt, &pkg_stage, &bundle_dir, &player_exe);

        let s4 = tmp.path().join("04-player-2d-skinned-rig-cold.png");
        let st = Command::new(bundle_dir.join("rigquest.exe"))
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "18",
                "--smoke-out",
                &s4.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .status()
            .unwrap();
        assert!(st.success(), "rigquest.exe --smoke-frames failed");
        let b4 = fs::read(&s4).unwrap();
        assert_png_rich("04-player-2d-skinned-rig-cold", &b4, 14);
        save_screenshot_if_requested("04-player-2d-skinned-rig-cold.png", &b4);
    });
}
