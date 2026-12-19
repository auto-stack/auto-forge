use forge_app::InteractionMode;
use forge_outputs::OutputBackend;
use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction, WindowClickOutcome};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

const VIEW3D_SRC: &str = r#"use std.age_math3d.Mat4
use std.age_math3d.Vec3

node DualBeaconScene {
    model {
        var north_y float = 0.25
        var south_y float = 0.0
    }
    view-3d {
        camera3d cam {
            eye: (0.0, 2.8, 7.5)
            target: (0.0, 0.0, 0.0)
            fov: 48.0
        }
        directionalLight sun {
            direction: (0.5, 0.8, 0.6)
            color: (1.0, 0.95, 0.85)
            energy: 1.6
        }
        primitive3d beacon_north {
            kind: "cylinder"
            radius: 0.45
            height: 1.4
            position: (-2.0, .north_y, -0.4)
            color: (0.95, 0.55, 0.2)
            metallic: 0.4
            roughness: 0.3
            pickable: true
        }
        primitive3d beacon_south {
            kind: "cylinder"
            radius: 0.45
            height: 1.4
            position: (2.0, .south_y, -0.4)
            color: (0.25, 0.75, 0.95)
            metallic: 0.4
            roughness: 0.3
            pickable: true
        }
    }
}
"#;

const APP_SRC: &str = r#"widget App {
    msg { Inc }
    model {
        var count int = 0
        var color str = "blue"
    }
    view {
        col {
            text `Count: ${.count}`
            button "+1" { onclick: .Inc }
        }
    }
    on {
        .Inc -> { .count += 1 }
    }
}
"#;

const TOPDOWN_MAIN: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/main.at");
const TOPDOWN_RES: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/resources.at");
const TOPDOWN_TARGET: &str = include_str!("../../../fixtures/plan003/topdown-2d/src/target.at");
const TOPDOWN_ATLAS: &[u8] =
    include_bytes!("../../../fixtures/plan003/topdown-2d/assets/atlas.png");

fn create_app_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/main.at"), APP_SRC).unwrap();
}

fn create_view3d_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("pac.at"),
        "name: \"beacon-route\"\nversion: \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/main.at"), VIEW3D_SRC).unwrap();
}

fn create_2d_project(dir: &Path) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::create_dir_all(dir.join("assets")).unwrap();
    fs::write(dir.join("src/main.at"), TOPDOWN_MAIN).unwrap();
    fs::write(dir.join("src/resources.at"), TOPDOWN_RES).unwrap();
    fs::write(dir.join("src/target.at"), TOPDOWN_TARGET).unwrap();
    fs::write(dir.join("assets/atlas.png"), TOPDOWN_ATLAS).unwrap();
}

#[test]
fn v_window_occluder_blocks_viewport_click() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("view3d_occ");
    create_view3d_project(&proj_dir);

    let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
    let mut rt = StudioRuntime::open(&proj_dir, 1280, 720).unwrap();
    assert!(!rt.overlay_drawn());
    rt.handle_overlay_msg(StudioOverlayMsg::ToggleCommands)
        .unwrap();
    comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

    let toolbar_bounds = comp
        .studio_surface
        .widget_bounds(&rt.overlay_ui, Id::from("studio-toolbar"))
        .expect("toolbar bounds must exist");
    let pt = [
        toolbar_bounds.x + toolbar_bounds.width * 0.5,
        toolbar_bounds.y + toolbar_bounds.height * 0.5,
    ];
    let outcome = comp.route_window_left_click(&mut rt, pt, false).unwrap();
    assert_eq!(outcome, WindowClickOutcome::StudioOverlay);
    assert!(rt.session.selection.is_none());
    assert_eq!(rt.product_events_dispatched, 0);

    comp.execute_workspace_script_step(0, &StudioScriptAction::HostEscape, &mut rt)
        .unwrap();
    rt.handle_overlay_msg(StudioOverlayMsg::ToggleInspector)
        .unwrap();
    assert!(!rt.overlay_ui.inspector_visible());
    let target = comp
        .view3d
        .as_ref()
        .unwrap()
        .screen_point_for_instance("beacon_north")
        .unwrap();
    let hit = comp.route_window_left_click(&mut rt, target, true).unwrap();
    assert_eq!(
        hit,
        WindowClickOutcome::Picked3d {
            instance: Some("beacon_north".into())
        }
    );
    let selection = rt.session.selection.clone();
    assert!(!rt.overlay_ui.inspector_visible());
    rt.handle_overlay_msg(StudioOverlayMsg::ToggleInspector)
        .unwrap();
    comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

    let insp_bounds = comp
        .studio_surface
        .widget_bounds(&rt.overlay_ui, Id::from("studio-inspector"))
        .expect("inspector bounds must exist");
    let insp_pt = [
        insp_bounds.x + insp_bounds.width * 0.5,
        insp_bounds.y + insp_bounds.height * 0.5,
    ];
    let outcome2 = comp
        .route_window_left_click(&mut rt, insp_pt, true)
        .unwrap();
    assert_eq!(outcome2, WindowClickOutcome::StudioOverlay);
    assert_eq!(rt.session.selection, selection);

    rt.session.close();
}

#[test]
fn v_window_create_mode_clicks_product_and_alt_picks() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("app_create_alt");
    create_app_project(&proj_dir);

    let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
    let mut rt = StudioRuntime::open(&proj_dir, 1280, 720).unwrap();
    comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

    assert_eq!(rt.session.dispatcher.mode, InteractionMode::Create);

    // Center-left viewport click outside overlay panels routes to ProductSurface in Create mode.
    let viewport_pt = [360.0, 320.0];
    assert!(!comp.point_hits_overlay(&rt, viewport_pt));
    let out_create = comp
        .route_window_left_click(&mut rt, viewport_pt, false)
        .unwrap();
    assert_eq!(out_create, WindowClickOutcome::ProductSurface);
    assert!(rt.session.selection.is_none());

    assert_eq!(
        comp.route_window_left_click(&mut rt, viewport_pt, true)
            .unwrap(),
        WindowClickOutcome::PickedUi { selected: None }
    );
    assert!(
        rt.session.selection.is_none(),
        "No first-field fallback on empty space"
    );
    let button = forge_studio::product_pick::components(&mut comp.product_surface, &rt)
        .into_iter()
        .find(|h| h.tag == "button")
        .unwrap();
    let viewport_pt = [button.bounds.center_x(), button.bounds.center_y()];
    // Alt + Left Click in Create mode routes to Viewport Pick instead of triggering product actions.
    let out_alt = comp
        .route_window_left_click(&mut rt, viewport_pt, true)
        .unwrap();
    assert!(matches!(out_alt, WindowClickOutcome::PickedUi { .. }));
    assert!(
        rt.session.selection.is_some(),
        "Alt+Click in Create mode should select an editable UI target"
    );
    assert_eq!(rt.product_events_dispatched, 0);
    assert_eq!(
        rt.session
            .selection
            .as_ref()
            .unwrap()
            .source_key
            .as_ref()
            .unwrap()
            .member_path,
        button.member
    );

    // Play mode always routes to ProductSurface even if Alt is held and cursor overlaps former toolbar area.
    rt.session.set_mode(InteractionMode::Play);
    rt.sync_surfaces();
    let out_play = comp
        .route_window_left_click(&mut rt, [20.0, 20.0], true)
        .unwrap();
    assert_eq!(out_play, WindowClickOutcome::ProductSurface);

    rt.session.close();
}

#[test]
fn v_window_edit_mode_picks_2d_and_3d() {
    // 1. 3D picking in Edit mode: hit clears/selects cleanly, sky clears selection & highlight.
    {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("edit_3d");
        create_view3d_project(&proj_dir);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj_dir, 1280, 720).unwrap();
        rt.session.set_mode(InteractionMode::Edit);
        rt.sync_surfaces();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        let pt_north = comp
            .view3d
            .as_ref()
            .unwrap()
            .screen_point_for_instance("beacon_north")
            .expect("beacon_north visible in Edit frame");
        assert!(!comp.point_hits_overlay(&rt, pt_north));
        let out_3d = comp
            .route_window_left_click(&mut rt, pt_north, false)
            .unwrap();
        assert_eq!(
            out_3d,
            WindowClickOutcome::Picked3d {
                instance: Some("beacon_north".into()),
            }
        );
        assert_eq!(rt.selected_instance_name(), Some("beacon_north"));

        // Clicking empty sky clears the selection, 3D highlight and toolkit.
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-toolkit"))
            .is_some());
        let sky_pt = [480.0, 95.0];
        assert!(!comp.point_hits_overlay(&rt, sky_pt));
        let sky = comp
            .route_window_left_click(&mut rt, sky_pt, false)
            .unwrap();
        assert_eq!(sky, WindowClickOutcome::Picked3d { instance: None });
        assert!(rt.session.selection.is_none());
        assert!(!rt.overlay_drawn());
        comp.view3d.take();
        rt.session.close();
    }

    // 2. 2D picking in Edit mode: hitting a shape selects it, empty canvas clears selection.
    {
        let tmp = TempDir::new().unwrap();
        let proj_dir = tmp.path().join("edit_2d");
        create_2d_project(&proj_dir);

        let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
        let mut rt = StudioRuntime::open(&proj_dir, 1280, 720).unwrap();
        rt.session.set_mode(InteractionMode::Edit);
        rt.sync_surfaces();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        let first_shape = rt
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| s.visible)
            .expect("visible 2D shape")
            .clone();
        let vp = rt.session.viewport;
        let zoom = if vp.zoom.abs() < 1e-6 { 1.0 } else { vp.zoom };
        let hit_pt = [
            vp.width * 0.5 + (first_shape.x - vp.pan_x) * zoom,
            vp.height * 0.5 - (first_shape.y - vp.pan_y) * zoom,
        ];
        let out_2d = comp
            .route_window_left_click(&mut rt, hit_pt, false)
            .unwrap();
        assert_eq!(
            out_2d,
            WindowClickOutcome::Picked2d {
                instance: Some(first_shape.instance_name.clone()),
            }
        );
        assert_eq!(
            rt.selected_instance_name(),
            Some(first_shape.instance_name.as_str())
        );

        let empty_pt = [vp.width * 0.05 + 16.0, vp.height * 0.5];
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-toolkit"))
            .is_some());
        assert!(!comp.point_hits_overlay(&rt, empty_pt));
        let out_clear = comp
            .route_window_left_click(&mut rt, empty_pt, false)
            .unwrap();
        assert_eq!(out_clear, WindowClickOutcome::Picked2d { instance: None });
        assert!(rt.session.selection.is_none());
        assert!(!rt.overlay_drawn());
        rt.session.close();
    }
}

#[test]
fn v_window_export_buttons_open_modal_with_backend() {
    let tmp = TempDir::new().unwrap();
    let proj_dir = tmp.path().join("export_toolbar");
    create_app_project(&proj_dir);

    let mut comp = StudioCompositor::new(1280, 720, 1.0).unwrap();
    let mut rt = StudioRuntime::open(&proj_dir, 1280, 720).unwrap();
    comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

    assert!(!rt.export_modal.open);

    comp.execute_workspace_script_step(
        0,
        &StudioScriptAction::ClickOverlayButton {
            id: "export-ac".into(),
        },
        &mut rt,
    )
    .unwrap();
    assert!(rt.export_modal.open);
    assert_eq!(rt.export_modal.backend, OutputBackend::Ac);

    comp.execute_workspace_script_step(
        1,
        &StudioScriptAction::ClickOverlayButton {
            id: "export-a2r".into(),
        },
        &mut rt,
    )
    .unwrap();
    assert!(rt.export_modal.open);
    assert_eq!(rt.export_modal.backend, OutputBackend::A2r);

    rt.session.close();
}
