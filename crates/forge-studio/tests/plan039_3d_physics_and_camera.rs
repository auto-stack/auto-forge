use forge_app::InteractionMode;
use forge_runtime::physics3d::{ColliderBox3d, Play3dWorld, Player3dConfig, FIXED_PLAY3D_DT};
use forge_runtime::ProjectProfileKind;
use forge_studio::compositor::WindowClickOutcome;
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn spawn_8mb<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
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

fn run_step(comp: &mut StudioCompositor, rt: &mut StudioRuntime, action: StudioScriptAction) {
    comp.execute_workspace_script_step(0, &action, rt).unwrap();
}

fn write_3d_platform_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("pac.at"),
        r#"app "sky_ruins_test" {
    scene: "game-3d"
}
"#,
    )
    .unwrap();
    fs::write(
        dir.join("src/main.at"),
        r#"// Multi-platform 3D Ruins Scene (PLAN-039)
node SkyRuins {
    view-3d {
        camera3d cam {
            eye: (0.0, 5.2, 12.5)
            target: (0.0, 1.0, 0.0)
            fov: 48.0
        }
        hemisphereLight hemi {
            sky_color: (0.45, 0.62, 0.92)
            ground_color: (0.20, 0.16, 0.14)
            energy: 0.85
        }
        directionalLight sun {
            direction: (0.45, 0.65, 0.55)
            color: (1.0, 0.82, 0.56)
            energy: 1.9
        }
        pointLight shrine_glow {
            position: (0.0, 2.8, -1.8)
            color: (0.35, 0.85, 1.0)
            energy: 4.0
            distance: 16.0
            decay: 2.0
        }
        primitive3d ground {
            kind: "box"
            width: 14.0
            height: 0.6
            depth: 14.0
            position: (0.0, -0.3, 0.0)
            scale: (1.0, 1.0, 1.0)
            color: (0.20, 0.30, 0.28)
            pickable: false
        }
        primitive3d step_platform {
            kind: "box"
            width: 3.6
            height: 1.0
            depth: 3.2
            position: (0.0, 0.5, -1.6)
            scale: (1.0, 1.0, 1.0)
            color: (0.42, 0.46, 0.55)
            pickable: true
        }
        primitive3d tower_wall {
            kind: "box"
            width: 1.4
            height: 3.4
            depth: 3.2
            position: (-4.2, 1.7, 0.5)
            scale: (1.0, 1.0, 1.0)
            color: (0.58, 0.52, 0.46)
            pickable: true
        }
        primitive3d lighthouse_a {
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 2.4
            position: (-3.2, 1.2, -3.2)
            scale: (1.0, 1.0, 1.0)
            color: (0.90, 0.88, 0.84)
            pickable: true
        }
        primitive3d lighthouse_b {
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 2.8
            position: (3.2, 1.4, -3.2)
            scale: (1.0, 1.0, 1.0)
            color: (0.95, 0.62, 0.26)
            pickable: true
        }
    }
}
"#,
    )
    .unwrap();
}

#[test]
fn v_play3d_physics_ground_jump_wall_and_fall_respawn() {
    let colliders = vec![
        ColliderBox3d {
            name: "ground".into(),
            min: [-7.0, -0.6, -7.0],
            max: [7.0, 0.0, 7.0],
            is_solid: true,
        },
        ColliderBox3d {
            name: "step".into(),
            min: [-1.8, 0.0, -3.2],
            max: [1.8, 1.0, 0.0],
            is_solid: true,
        },
        ColliderBox3d {
            name: "wall".into(),
            min: [2.4, 0.0, -2.0],
            max: [3.4, 3.0, 2.0],
            is_solid: true,
        },
    ];
    let mut world = Play3dWorld::new(
        Player3dConfig {
            spawn_pos: [0.0, 1.2, 2.2],
            ..Player3dConfig::default()
        },
        colliders,
    );

    // 1) Gravity landing
    for _ in 0..45 {
        world.step_fixed(FIXED_PLAY3D_DT, [0.0, 0.0], false);
    }
    assert!(world.grounded);
    assert!(world.pos[1].abs() < 0.02);

    // 2) Jump onto step platform at z <= 0.0, y = 1.0
    for f in 0..55 {
        world.step_fixed(FIXED_PLAY3D_DT, [0.0, 1.0], f < 8);
    }
    assert!(world.jump_count >= 1);
    assert!(
        world.pos[1] >= 0.95 && world.grounded,
        "expected hero on step platform y>=0.95, got {:?}",
        world.pos
    );

    // 3) Wall collision & sliding (hero starts clear of step platform at x=2.4 toward wall x=3.2)
    let wall_world = Play3dWorld::new(
        Player3dConfig {
            spawn_pos: [2.4, 0.0, 0.5],
            ..Player3dConfig::default()
        },
        vec![
            ColliderBox3d {
                name: "ground".into(),
                min: [-7.0, -0.6, -7.0],
                max: [7.0, 0.0, 7.0],
                is_solid: true,
            },
            ColliderBox3d {
                name: "wall".into(),
                min: [3.2, 0.0, -3.0],
                max: [4.2, 3.0, 2.0],
                is_solid: true,
            },
        ],
    );
    world = wall_world;
    world.grounded = true;
    for _ in 0..35 {
        world.step_fixed(FIXED_PLAY3D_DT, [1.0, 1.0], false);
    }
    assert!(world.pos[0] <= 3.2 - world.config.radius + 0.02);
    assert!(world.pos[2] < -0.5);
    assert!(world.wall_hit_count >= 1);

    // 4) Fall off world & respawn
    world.pos = [0.0, 0.0, -8.5];
    let mut respawned = false;
    for _ in 0..90 {
        if world
            .step_fixed(FIXED_PLAY3D_DT, [0.0, 0.0], false)
            .respawned_just_now
        {
            respawned = true;
            break;
        }
    }
    assert!(respawned);
    assert!((world.pos[2] - 0.5).abs() < 0.02);
}

#[test]
fn v_studio_3d_play_movement_camera_follow_and_edit_restore() {
    spawn_8mb(|| {
        let tmp = TempDir::new().unwrap();
        write_3d_platform_project(tmp.path());

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(tmp.path(), 1280, 720).unwrap();
        assert_eq!(rt.session.live.profile, ProjectProfileKind::View3d);

        // Select an instance in Edit mode so Gizmo is visible before Play
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::ClickOverlayButton {
                id: "mode-edit".into(),
            },
        );
        rt.workbench.sync_hierarchy(&mut rt.session);
        if let Some(idx) = rt
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|n| n.instance_name == "lighthouse_a")
        {
            rt.select_hierarchy_node(idx);
        }
        rt.sync_surfaces();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let pre_play_cam = comp.view3d.as_ref().unwrap().camera_eye_target();
        let (png_edit, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("01_studio_3d_edit_before_play", &png_edit, 40);
        save_screenshot_if_requested("01_studio_3d_edit_before_play.png", &png_edit);

        // Press F5 to enter Play mode -> Edit gizmo hidden, Play3dWorld & HUD active
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SendKey {
                key: "F5".into(),
                ctrl: false,
            },
        );
        assert_eq!(rt.session.dispatcher.mode, InteractionMode::Play);
        assert!(rt.play_3d_world.is_some());
        assert!(!rt.overlay_drawn());
        assert_eq!(
            comp.route_window_left_click(&mut rt, [640.0, 360.0], false)
                .unwrap(),
            WindowClickOutcome::ProductSurface
        );

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let spawn_cam = comp.view3d.as_ref().unwrap().camera_eye_target();
        let spawn_pos = rt.play_3d_world.as_ref().unwrap().pos;
        let (png_spawn, sha_spawn, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("02_studio_3d_play_spawn", &png_spawn, 40);
        save_screenshot_if_requested("02_studio_3d_play_spawn.png", &png_spawn);

        // Move forward + jump onto elevated step_platform using StepPlay
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::StepPlay {
                frames: 48,
                keys: vec!["w".into(), "space".into()],
                dt: 1.0 / 60.0,
            },
        );
        let moved_pos = rt.play_3d_world.as_ref().unwrap().pos;
        assert!(
            moved_pos[2] < spawn_pos[2] - 1.5,
            "expected hero moved toward -Z: spawn={spawn_pos:?}, moved={moved_pos:?}"
        );
        assert!(rt.play_3d_world.as_ref().unwrap().jump_count >= 1);

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let moved_cam = comp.view3d.as_ref().unwrap().camera_eye_target();
        assert!(
            (moved_cam.0[2] - spawn_cam.0[2]).abs() > 0.8,
            "follow camera eye should track hero: spawn={:?}, moved={:?}",
            spawn_cam.0,
            moved_cam.0
        );
        let (png_move, sha_move, _) = comp.capture_png_and_stats().unwrap();
        assert_ne!(
            sha_move, sha_spawn,
            "moved 3D Play frame should differ from spawn"
        );
        assert_png_rich("03_studio_3d_play_move_jump", &png_move, 40);
        save_screenshot_if_requested("03_studio_3d_play_move_jump.png", &png_move);

        // Toggle F3 Play Debug overlay and capture
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SendKey {
                key: "F3".into(),
                ctrl: false,
            },
        );
        assert!(rt.play_debug.enabled);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .product_surface
            .widget_bounds(&rt.product_ui, Id::from("play-3d-hud"))
            .is_some());
        assert!(comp
            .product_surface
            .widget_bounds(&rt.product_ui, Id::from("play-3d-debug"))
            .is_some());
        let (png_dbg, _, _) = comp.capture_png_and_stats().unwrap();
        assert_png_rich("04_studio_3d_play_debug", &png_dbg, 40);
        save_screenshot_if_requested("04_studio_3d_play_debug.png", &png_dbg);

        // Escape exits Play, clears dynamic visuals, and restores pre-Play camera
        run_step(
            &mut comp,
            &mut rt,
            StudioScriptAction::SendKey {
                key: "Escape".into(),
                ctrl: false,
            },
        );
        assert_eq!(rt.session.dispatcher.mode, InteractionMode::Create);
        assert!(rt.play_3d_world.is_none());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let restored_cam = comp.view3d.as_ref().unwrap().camera_eye_target();
        assert!(
            (restored_cam.0[2] - pre_play_cam.0[2]).abs() < 0.05
                && (restored_cam.1[1] - pre_play_cam.1[1]).abs() < 0.05,
            "camera should restore on exiting Play: expected={pre_play_cam:?}, got={restored_cam:?}"
        );
    });
}
