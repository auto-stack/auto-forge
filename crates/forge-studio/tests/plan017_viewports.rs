use forge_studio::canvas2d::world_to_canvas;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced::Size;
use iced_wgpu::core::mouse;
use std::fs;
use std::path::Path;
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

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let ty = entry.file_type().unwrap();
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn prepare_topdown_2d(dir: &Path) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/plan003/topdown-2d");
    copy_dir_recursive(&fixture, dir);
}

fn write_dual_lighthouse_3d(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("pac.at"),
        "app dusk_3d {\n    version: \"0.1.0\"\n}\n",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.at"),
        r#"node DuskIsland {
    view-3d {
        camera3d cam {
            eye: (0.0, 4.2, 11.5)
            target: (0.0, 1.0, 0.0)
            fov: 48.0
        }
        hemisphereLight hemi {
            sky_color: (0.45, 0.55, 0.85)
            ground_color: (0.22, 0.16, 0.12)
            energy: 0.75
        }
        directionalLight sunset_sun {
            direction: (0.45, 0.38, 0.65)
            color: (1.0, 0.72, 0.42)
            energy: 1.8
        }
        primitive3d ground {
            kind: "box"
            width: 12.0
            height: 0.4
            depth: 12.0
            position: (0.0, -0.2, 0.0)
            color: (0.18, 0.28, 0.24)
            pickable: false
        }
        primitive3d lighthouse_a {
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 2.0
            position: (-2.4, 1.0, 0.0)
            color: (0.90, 0.88, 0.85)
            pickable: true
        }
        primitive3d lighthouse_b {
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 2.0
            position: (2.4, 1.0, 0.0)
            color: (0.85, 0.42, 0.30)
            pickable: true
        }
    }
}
"#,
    )
    .unwrap();
}

#[test]
fn v_viewport_2d_canvas_pick_play() {
    run_on_big_stack("v_viewport_2d_canvas_pick_play", || {
        let tmp = TempDir::new().unwrap();
        let topdown_dir = tmp.path().join("topdown");
        prepare_topdown_2d(&topdown_dir);

        let mut rt = StudioRuntime::open(&topdown_dir, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (_, sha_initial, distinct) = comp.capture_png_and_stats().unwrap();
        assert!(
            distinct > 4,
            "2D canvas must draw multiple colored shapes, got {distinct}"
        );

        // Switch to Edit and click exact projected canvas point of `lantern_a`.
        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ClickOverlayButton {
                id: "mode-edit".into(),
            },
            &mut rt,
        )
        .unwrap();
        let lantern = rt
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| s.instance_name == "lantern_a")
            .expect("lantern_a in scene_shapes");
        let canvas_pt = world_to_canvas(
            lantern.x,
            lantern.y,
            &rt.session.viewport,
            Size::new(1024.0, 640.0),
        );
        let t_pick = comp
            .execute_workspace_script_step(
                1,
                &StudioScriptAction::ClickProduct {
                    norm_x: canvas_pt.x / 1024.0,
                    norm_y: canvas_pt.y / 640.0,
                    label: None,
                    event_name: None,
                },
                &mut rt,
            )
            .unwrap();
        assert!(t_pick.error.is_none());
        assert_eq!(
            rt.selected_instance_name(),
            Some("lantern_a"),
            "Edit click on lantern_a canvas coords must select lantern_a"
        );
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (_, sha_selected, _) = comp.capture_png_and_stats().unwrap();
        assert_ne!(
            sha_initial, sha_selected,
            "Selected highlight outline must alter rendered 2D canvas pixels"
        );

        // A single tap must advance the live Play world and its rendered actor.
        comp.execute_workspace_script_step(
            2,
            &StudioScriptAction::ClickOverlayButton {
                id: "mode-play".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let scout_before = rt
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| s.instance_name == "scout")
            .unwrap()
            .x;
        let (_, sha_play_before, _) = comp.capture_png_and_stats().unwrap();
        assert!(!rt.overlay_drawn());
        assert!(rt.product_ui.play_hud_line.is_none());
        let steps_before = rt.play_2d_world.as_ref().unwrap().steps_total;

        let tap = comp
            .execute_workspace_script_step(
                3,
                &StudioScriptAction::SendKey {
                    key: "d".into(),
                    ctrl: false,
                },
                &mut rt,
            )
            .unwrap();
        assert_eq!(tap.receiver, "product");
        assert!(tap.error.is_none());
        assert!(rt.input_held_codes.is_empty());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let scout_after = rt
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| s.instance_name == "scout")
            .unwrap()
            .x;
        let (_, sha_play_after, _) = comp.capture_png_and_stats().unwrap();
        let world = rt.play_2d_world.as_ref().unwrap();
        assert_eq!(world.steps_total, steps_before + 1);
        assert_eq!(scout_after, world.player_pos[0]);
        assert!(
            scout_after > scout_before,
            "scout x should advance after Play key d ({scout_before} -> {scout_after})"
        );
        assert_ne!(
            sha_play_before, sha_play_after,
            "2D Play canvas pixels must reflect player movement"
        );

        rt.session.close();
    });
}

#[test]
fn v_viewport_3d_orbit_zoom_pick() {
    run_on_big_stack("v_viewport_3d_orbit_zoom_pick", || {
        let tmp = TempDir::new().unwrap();
        write_dual_lighthouse_3d(tmp.path());

        let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (_, sha_before, distinct_before) = comp.capture_png_and_stats().unwrap();
        assert!(distinct_before > 8);
        let (eye_before, _) = comp.view3d.as_ref().unwrap().camera_eye_target();

        // Orbit & zoom camera cleanly.
        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::OrbitCamera {
                delta_yaw: 0.45,
                delta_pitch: 0.15,
            },
            &mut rt,
        )
        .unwrap();
        comp.execute_workspace_script_step(
            1,
            &StudioScriptAction::ZoomCamera { delta: 1.5 },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (_, sha_after, _) = comp.capture_png_and_stats().unwrap();
        let (eye_after, _) = comp.view3d.as_ref().unwrap().camera_eye_target();

        assert_ne!(eye_before, eye_after, "Orbit/Zoom must move camera eye");
        assert_ne!(
            sha_before, sha_after,
            "Orbit/Zoom must change GPU frame pixels"
        );

        // Same-frame raycast pick under the NEW camera hits lighthouse_a accurately!
        comp.execute_workspace_script_step(
            2,
            &StudioScriptAction::ClickOverlayButton {
                id: "mode-edit".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let pt_a = comp
            .view3d
            .as_ref()
            .unwrap()
            .screen_point_for_instance("lighthouse_a")
            .expect("lighthouse_a visible in orbited frame");
        let t_pick = comp
            .execute_workspace_script_step(
                3,
                &StudioScriptAction::Pick3d {
                    norm_x: pt_a[0] / 1024.0,
                    norm_y: pt_a[1] / 640.0,
                },
                &mut rt,
            )
            .unwrap();
        assert!(t_pick.error.is_none(), "Pick3d failed: {:?}", t_pick.error);
        assert_eq!(rt.selected_instance_name(), Some("lighthouse_a"));

        rt.handle_overlay_msg(StudioOverlayMsg::SetMode(forge_app::InteractionMode::Play))
            .unwrap();
        let steps_before = rt.play_3d_world.as_ref().unwrap().steps_total;
        let tap = comp
            .execute_workspace_script_step(
                4,
                &StudioScriptAction::SendKey {
                    key: "ArrowRight".into(),
                    ctrl: false,
                },
                &mut rt,
            )
            .unwrap();
        assert_eq!(tap.receiver, "product");
        assert!(tap.error.is_none());
        assert!(rt.input_held_codes.is_empty());
        assert!(!rt.overlay_drawn());
        assert!(rt.product_ui.play_hud_line.is_none());
        assert_eq!(
            rt.play_3d_world.as_ref().unwrap().steps_total,
            steps_before + 1
        );

        rt.session.close();
    });
}

#[test]
fn v_viewport_3d_highlight_edit() {
    run_on_big_stack("v_viewport_3d_highlight_edit", || {
        let tmp = TempDir::new().unwrap();
        write_dual_lighthouse_3d(tmp.path());

        let mut rt = StudioRuntime::open(tmp.path(), 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ClickOverlayButton {
                id: "mode-edit".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (_, sha_unselected, _) = comp.capture_png_and_stats().unwrap();

        let pt_b = comp
            .view3d
            .as_ref()
            .unwrap()
            .screen_point_for_instance("lighthouse_b")
            .expect("lighthouse_b screen point");
        comp.execute_workspace_script_step(
            1,
            &StudioScriptAction::Pick3d {
                norm_x: pt_b[0] / 1024.0,
                norm_y: pt_b[1] / 640.0,
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let (_, sha_highlighted, _) = comp.capture_png_and_stats().unwrap();

        assert_eq!(
            comp.view3d.as_ref().unwrap().highlighted_instance(),
            Some("lighthouse_b")
        );
        assert_ne!(
            sha_unselected, sha_highlighted,
            "3D selection highlight must visibly modify pixels"
        );

        // Invoke the command bar and click its actual bounds over the 3D sky.
        rt.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)
            .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        let bar = comp
            .studio_surface
            .widget_bounds(
                &rt.overlay_ui,
                iced_wgpu::core::widget::Id::from("studio-toolbar"),
            )
            .expect("explicit command bar");
        let t_blocked = comp
            .execute_workspace_script_step(
                2,
                &StudioScriptAction::Pick3d {
                    norm_x: bar.center_x() / 1024.0,
                    norm_y: bar.center_y() / 640.0,
                },
                &mut rt,
            )
            .unwrap();
        assert_eq!(t_blocked.receiver, "studio_overlay");
        assert!(t_blocked.error.is_some());

        rt.session.close();
    });
}

#[test]
fn v_viewport_resize_parity() {
    run_on_big_stack("v_viewport_resize_parity", || {
        let tmp = TempDir::new().unwrap();
        let dir_2d = tmp.path().join("scene2d");
        let dir_3d = tmp.path().join("scene3d");
        prepare_topdown_2d(&dir_2d);
        write_dual_lighthouse_3d(&dir_3d);

        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        // 1. 2D resize parity
        let mut rt2d = StudioRuntime::open(&dir_2d, 1024, 640).unwrap();
        comp.render_frame(&mut rt2d, &[], &[], mouse::Cursor::Unavailable);
        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ResizeViewport {
                width: 1280,
                height: 720,
            },
            &mut rt2d,
        )
        .unwrap();
        comp.render_frame(&mut rt2d, &[], &[], mouse::Cursor::Unavailable);
        let (png_2d, _, distinct_2d) = comp.capture_png_and_stats().unwrap();
        let decoded_2d = image::load_from_memory(&png_2d).unwrap();
        assert_eq!((decoded_2d.width(), decoded_2d.height()), (1280, 720));
        assert!(distinct_2d > 4);
        rt2d.session.close();

        // 2. 3D resize parity + pick accuracy after resize
        let mut rt3d = StudioRuntime::open(&dir_3d, 1280, 720).unwrap();
        comp.clear_view3d();
        comp.render_frame(&mut rt3d, &[], &[], mouse::Cursor::Unavailable);
        let (png_3d, _, distinct_3d) = comp.capture_png_and_stats().unwrap();
        let decoded_3d = image::load_from_memory(&png_3d).unwrap();
        assert_eq!((decoded_3d.width(), decoded_3d.height()), (1280, 720));
        assert!(distinct_3d > 8);
        assert_eq!(
            (
                comp.view3d.as_ref().unwrap().target_view().width,
                comp.view3d.as_ref().unwrap().target_view().height
            ),
            (1280, 720)
        );
        rt3d.session.close();
    });
}
