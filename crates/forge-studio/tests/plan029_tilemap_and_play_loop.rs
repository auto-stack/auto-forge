use agp::render2d::tileset::{AutoTileMode, TileSetV2};
use forge_app::InteractionMode;
use forge_outputs::{
    build_standalone_bundle, OutputBackend, OutputRequest, StandaloneBundleRequest,
};
use forge_project::{export_source_package, verify_source_package, SUPPORTED_SDK_VERSION};
use forge_runtime::tilemap2d::{ForgeTileMapDoc, DEFAULT_TILEMAP_REL, DEFAULT_TILESET_REL};
use forge_studio::tilemap_studio::TileTool;
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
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
    assert!(w >= 320 && h >= 240, "{label}: tiny PNG {w}x{h}");
    let mut colors = HashSet::new();
    for px in img.pixels().step_by(29) {
        colors.insert([px[0], px[1], px[2]]);
    }
    assert!(
        colors.len() >= min_distinct_rgb,
        "{label}: screenshot lacked visual variety: {} colors < {}",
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

fn create_tilemap_2d_project(dir: &Path) {
    let fix = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/plan003/topdown-2d");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::copy(fix.join("src/resources.at"), dir.join("src/resources.at")).unwrap();
    fs::copy(fix.join("src/target.at"), dir.join("src/target.at")).unwrap();
    fs::copy(fix.join("assets/atlas.png"), dir.join("assets/atlas.png")).unwrap();

    // Use the verified Topdown-2D fixture scaled to 32px tile world coords [0..256, 0..160].
    let main_src = fs::read_to_string(fix.join("src/main.at")).unwrap();
    let scaled_main = main_src
        .replace("position: (8.0, 0.0)", "position: (128.0, 80.0)")
        .replace("size: (12.0, 8.0)", "size: (256.0, 160.0)")
        .replace("position: (5.0, 0.0)", "position: (48.0, 48.0)")
        .replace("size: (0.8, 1.0)", "size: (22.0, 22.0)")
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

fn paint_test_arena_with_wall(comp: &mut StudioCompositor, rt: &mut StudioRuntime) {
    run_step(
        comp,
        rt,
        StudioScriptAction::ClickOverlayButton {
            id: "mode-edit".into(),
        },
    );
    run_step(
        comp,
        rt,
        StudioScriptAction::ClickOverlayButton {
            id: "studio-studios-toggle".into(),
        },
    );
    run_step(
        comp,
        rt,
        StudioScriptAction::ClickOverlayButton {
            id: "toggle-tilemap-paint".into(),
        },
    );
    run_step(
        comp,
        rt,
        StudioScriptAction::ClickOverlayButton {
            id: "tilemap-tool-autotile".into(),
        },
    );
    run_step(
        comp,
        rt,
        StudioScriptAction::ClickOverlayButton {
            id: "tilemap-terrain-ground".into(),
        },
    );
    for cy in 0..=4 {
        for cx in 0..=6 {
            run_step(comp, rt, StudioScriptAction::PaintTileCell { cx, cy });
        }
    }
    // Switch to brush + wall tile #4 (solid) and build a barrier right in front of Scout (cx=3).
    run_step(
        comp,
        rt,
        StudioScriptAction::ClickOverlayButton {
            id: "tilemap-tool-brush".into(),
        },
    );
    run_step(
        comp,
        rt,
        StudioScriptAction::ClickOverlayButton {
            id: "tilemap-terrain-wall".into(),
        },
    );
    for cy in 0..=4 {
        run_step(comp, rt, StudioScriptAction::PaintTileCell { cx: 3, cy });
    }
    run_step(
        comp,
        rt,
        StudioScriptAction::ClickOverlayButton {
            id: "tilemap-save-btn".into(),
        },
    );
}

#[test]
fn v_tileset_and_autotile_paint_undo_persist() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("game2d");
        create_tilemap_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "mode-edit".into(),
            },
        );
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
                id: "open-tileset-studio".into(),
            },
        );
        assert!(
            rt.tilemap.tileset_modal_open,
            "TileSet Studio modal should be open"
        );

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tileset-size-32".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tileset-mode-blob47".into(),
            },
        );
        assert_eq!(rt.tilemap.tile_px, 32);
        assert_eq!(rt.tilemap.autotile_mode, AutoTileMode::Blob47);

        // Verify toggling Solid on tile #4 and restoring it.
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tileset-tile-4".into(),
            },
        );
        assert!(rt.tilemap.selected_tile_solid());
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tileset-toggle-solid".into(),
            },
        );
        assert!(!rt.tilemap.selected_tile_solid());
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tileset-toggle-solid".into(),
            },
        );
        assert!(rt.tilemap.selected_tile_solid());

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tileset-save-btn".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tileset-close-btn".into(),
            },
        );
        assert!(!rt.tilemap.tileset_modal_open);

        // Open brush bar & paint connected 3x3 Blob-47 island.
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
                id: "toggle-tilemap-paint".into(),
            },
        );
        assert!(rt.tilemap.active_paint);
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tilemap-tool-autotile".into(),
            },
        );
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tilemap-terrain-ground".into(),
            },
        );
        for cy in 0..=2 {
            for cx in 0..=2 {
                run_step(
                    &mut comp,
                    &mut rt,
                    StudioScriptAction::PaintTileCell { cx, cy },
                );
            }
        }
        assert_eq!(rt.tilemap.tilemap.tile_count(), 9);
        assert_eq!(rt.tilemap.tilemap.get_cell(0, 1, 1).unwrap().mask, 255);
        let corner_mask = rt.tilemap.tilemap.get_cell(0, 0, 0).unwrap().mask;
        assert_ne!(corner_mask, 255, "corner tile should not have full 8-mask");

        // Paint a solid wall and exercise Undo / Redo.
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tilemap-tool-brush".into(),
            },
        );
        assert_eq!(rt.tilemap.tool, TileTool::Brush);
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tilemap-terrain-wall".into(),
            },
        );
        let wall_layer = rt.tilemap.selected_layer;
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::PaintTileCell { cx: 3, cy: 1 },
        );
        assert_eq!(rt.tilemap.tilemap.tile_count(), 10);
        assert!(rt
            .tilemap
            .tilemap
            .is_cell_solid(&rt.tilemap.tileset, wall_layer, 3, 1));

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tilemap-undo-btn".into(),
            },
        );
        assert_eq!(rt.tilemap.tilemap.tile_count(), 9);
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tilemap-redo-btn".into(),
            },
        );
        assert_eq!(rt.tilemap.tilemap.tile_count(), 10);

        // Save both JSON assets and verify disk reload + session project assets.
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tilemap-save-btn".into(),
            },
        );
        assert!(proj.join(DEFAULT_TILESET_REL).is_file());
        assert!(proj.join(DEFAULT_TILEMAP_REL).is_file());

        let reloaded_map = ForgeTileMapDoc::load_or_default(&proj, DEFAULT_TILEMAP_REL);
        let reloaded_ts = TileSetV2::load(&proj, DEFAULT_TILESET_REL).unwrap();
        assert_eq!(reloaded_map.tile_count(), 10);
        assert!(reloaded_map.is_cell_solid(&reloaded_ts, wall_layer, 3, 1));
    });
}

#[test]
fn v_2d_play_loop_60fps_physics_collision_and_cold_player() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("game2d");
        create_tilemap_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();
        paint_test_arena_with_wall(&mut comp, &mut rt);

        // Enter Play mode & drive continuous 60fps steps with D key held toward wall at cx=3 (x=96.0).
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "mode-play".into(),
            },
        );
        assert_eq!(rt.session.dispatcher.mode, InteractionMode::Play);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 8,
                keys: vec!["D".into()],
                dt: 1.0 / 60.0,
            },
        );
        let mid_pos = rt
            .play_2d_world
            .as_ref()
            .expect("Play2dWorld should exist in Play mode")
            .player_pos;
        assert!(
            mid_pos[0] > 48.0,
            "player should move right with D held: {:?}",
            mid_pos
        );

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 90,
                keys: vec!["D".into()],
                dt: 1.0 / 60.0,
            },
        );
        let world = rt.play_2d_world.as_ref().unwrap();
        assert!(
            world.player_pos[0] <= 96.0,
            "player tunneled past solid wall at x=96.0: {:?}",
            world.player_pos
        );
        assert!(
            world.wall_hit_count > 0,
            "expected solid wall collision count > 0, got {}",
            world.wall_hit_count
        );
        assert!(
            rt.play_hud_summary
                .as_deref()
                .is_some_and(|h| h.contains("PLAY 60Hz")),
            "expected live Play HUD summary, got {:?}",
            rt.play_hud_summary
        );

        // Build cold AC standalone bundle from the TileMap-authored project.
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
            product_name: "tilequest".into(),
            player_exe_path: player_exe.clone(),
            bundle_root: bundle_dir.clone(),
        })
        .unwrap();

        assert!(
            manifest.tilemap_2d.is_some(),
            "bundle-manifest should include tilemap_2d"
        );
        assert!(bundle_dir.join(DEFAULT_TILEMAP_REL).is_file());
        assert!(bundle_dir.join(DEFAULT_TILESET_REL).is_file());

        let rep_verify = tmp.path().join("verify-report.json");
        let status_v = Command::new(&player_exe)
            .args([
                "--verify",
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--report",
                &rep_verify.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status_v.success(), "forge-player --verify failed");
        let rep_v: Value = serde_json::from_str(&fs::read_to_string(&rep_verify).unwrap()).unwrap();
        assert_eq!(rep_v["passed"], Value::Bool(true));

        // Run 40 smoke frames pushing right (+X) and assert cold player stops before solid wall x=96.0!
        let smoke_png = tmp.path().join("cold-player.png");
        let smoke_rep = tmp.path().join("smoke-report.json");
        let status_s = Command::new(&player_exe)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "40",
                "--smoke-out",
                &smoke_png.to_string_lossy(),
                "--report",
                &smoke_rep.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .status()
            .unwrap();
        assert!(status_s.success(), "forge-player --smoke-frames failed");
        let png_bytes = fs::read(&smoke_png).unwrap();
        assert_png_rich("cold-player", &png_bytes, 14);
        let rep_s: Value = serde_json::from_str(&fs::read_to_string(&smoke_rep).unwrap()).unwrap();
        let px = rep_s["tick_world"][0].as_f64().unwrap();
        assert!(
            px > 48.0 && px <= 96.0,
            "cold player moved to x={px}, expected bounded inside (48.0, 96.0]"
        );
    });
}

#[test]
fn v_real_tilemap_studio_screenshots() {
    spawn_8mb(|| {
        let player_exe = ensure_player_exe();
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("game2d");
        create_tilemap_2d_project(&proj);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj, 1280, 720).unwrap();

        // 01: Studio with TileSet Studio modal open
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "mode-edit".into(),
            },
        );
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
                id: "open-tileset-studio".into(),
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png1, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01-studio-2d-tileset-modal", &png1, 16);
        save_screenshot_if_requested("01-studio-2d-tileset-modal.png", &png1);

        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tileset-close-btn".into(),
            },
        );

        // 02: Studio with floating brush bar + painted Blob47 tiles & solid walls
        paint_test_arena_with_wall(&mut comp, &mut rt);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png2, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02-studio-2d-autotile-paint", &png2, 16);
        save_screenshot_if_requested("02-studio-2d-autotile-paint.png", &png2);

        // Close brush bar before Play mode for clean Play screenshot
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "tilemap-paint-close".into(),
            },
        );

        // 03: Live 60Hz Play mode with movement + collision HUD badge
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
                frames: 45,
                keys: vec!["D".into()],
                dt: 1.0 / 60.0,
            },
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (png3, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("03-studio-2d-play-physics-hud", &png3, 16);
        save_screenshot_if_requested("03-studio-2d-play-physics-hud.png", &png3);

        // 04: Export standalone cold bundle and capture real forge-player.exe offscreen GPU frame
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
            product_name: "tilequest".into(),
            player_exe_path: player_exe.clone(),
            bundle_root: bundle_dir.clone(),
        })
        .unwrap();

        let player_png = tmp.path().join("04-player-2d-tilemap-cold.png");
        let status = Command::new(&player_exe)
            .args([
                "--bundle-dir",
                &bundle_dir.to_string_lossy(),
                "--smoke-frames",
                "30",
                "--smoke-out",
                &player_png.to_string_lossy(),
                "--width",
                "1280",
                "--height",
                "720",
            ])
            .status()
            .unwrap();
        assert!(status.success(), "forge-player offscreen capture failed");
        let png4 = fs::read(&player_png).unwrap();
        assert_png_rich("04-player-2d-tilemap-cold", &png4, 14);
        save_screenshot_if_requested("04-player-2d-tilemap-cold.png", &png4);
    });
}
