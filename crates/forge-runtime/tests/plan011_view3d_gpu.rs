use agp::renderer::capture::compare_png;
use forge_project::{ForgeProject, SourceKey};
use forge_runtime::view3d_gpu::{
    GizmoAxis3d, View3dGpuError, View3dGpuOwnerTracker, View3dGpuPickOutcome, View3dGpuSession,
};
use forge_runtime::{LanguagePort, ProjectProfileKind};
use glam::Vec3;
use std::collections::BTreeMap;
use std::fs;
use tempfile::TempDir;

fn dusk_view3d_source(b_scale_y: f32) -> String {
    format!(
        r#"// Native AGE view-3d Dusk Island Scene
node DuskIsland {{
    view-3d {{
        camera3d cam {{
            eye: (0.0, 4.2, 11.5)
            target: (0.0, 1.0, 0.0)
            fov: 48.0
        }}
        hemisphereLight hemi {{
            sky_color: (0.45, 0.55, 0.85)
            ground_color: (0.22, 0.16, 0.12)
            energy: 0.75
        }}
        directionalLight sunset_sun {{
            direction: (0.45, 0.38, 0.65)
            color: (1.0, 0.72, 0.42)
            energy: 1.8
        }}
        pointLight lantern {{
            position: (2.2, 3.0, 1.0)
            color: (1.0, 0.55, 0.2)
            energy: 3.5
            distance: 14.0
            decay: 2.0
        }}
        primitive3d ground {{
            kind: "box"
            width: 12.0
            height: 0.4
            depth: 12.0
            position: (0.0, -0.2, 0.0)
            scale: (1.0, 1.0, 1.0)
            color: (0.18, 0.28, 0.24)
            pickable: false
        }}
        primitive3d lighthouse_a {{
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 1.0
            position: (-2.4, 1.0, 0.0)
            scale: (1.0, 2.0, 1.0)
            color: (0.90, 0.88, 0.85)
            pickable: true
        }}
        primitive3d lighthouse_b {{
            kind: "cylinder"
            radius_top: 0.45
            radius_bottom: 0.65
            height: 1.0
            position: (2.4, 1.0, 0.0)
            scale: (1.0, {b_scale_y:.1}, 1.0)
            color: (0.95, 0.55, 0.22)
            pickable: true
        }}
    }}
}}
"#
    )
}

fn create_view3d_project(dir: &std::path::Path, b_scale_y: f32) -> ForgeProject {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/main.at"), dusk_view3d_source(b_scale_y)).unwrap();
    ForgeProject::open(dir).unwrap()
}

#[test]
fn v_view3d_compile_render() {
    let tmp = TempDir::new().unwrap();
    let project = create_view3d_project(tmp.path(), 2.0);
    let verified = LanguagePort::verify_project(&project.source_files).unwrap();
    assert_eq!(verified.profile, ProjectProfileKind::View3d);

    let tracker = View3dGpuOwnerTracker::new();
    let mut sess = View3dGpuSession::open_project(
        &project.source_files,
        Some(&project.source_index),
        project.revision.seq,
        480,
        320,
        Some(&tracker),
    )
    .unwrap();
    assert_eq!(tracker.active_count(), 1);

    let cap = sess.render_frame_png().unwrap();
    assert!(!cap.png_bytes.is_empty());
    assert!(
        cap.distinct_rgb_samples > 10,
        "GPU 3D frame must show real shaded scene variance (samples={})",
        cap.distinct_rgb_samples
    );
    assert_eq!(cap.instance_count, 3);

    sess.close();
    assert_eq!(tracker.active_count(), 0);
}

#[test]
fn v_view3d_pick_sync() {
    let tmp = TempDir::new().unwrap();
    let project = create_view3d_project(tmp.path(), 2.0);
    let tracker = View3dGpuOwnerTracker::new();
    let mut sess = View3dGpuSession::open_project(
        &project.source_files,
        Some(&project.source_index),
        project.revision.seq,
        640,
        360,
        Some(&tracker),
    )
    .unwrap();

    // Change aspect ratio and move camera cleanly, then render a fresh synchronized GPU frame.
    sess.resize(800, 400).unwrap();
    sess.set_camera([1.5, 4.8, 10.5], [0.2, 1.0, 0.0]).unwrap();
    let _cap = sess.render_frame_png().unwrap();

    let b_screen = sess
        .screen_point_for_instance("lighthouse_b")
        .expect("lighthouse_b projected point");

    // Same-frame raycast at projected GPU pixel hits lighthouse_b exclusively.
    let hit = sess
        .pick_at_logical_point(b_screen[0], b_screen[1], project.revision.seq, &[])
        .unwrap();
    match hit {
        View3dGpuPickOutcome::Hit {
            instance_name,
            source_key,
            ..
        } => {
            assert_eq!(instance_name, "lighthouse_b");
            let sk: SourceKey = source_key.expect("mapped SourceKey");
            assert!(sk.canonical().contains("lighthouse_b"));
        }
        other => panic!("expected Hit on lighthouse_b, got {other:?}"),
    }

    // UI occluder over the projected point blocks scene picking cleanly.
    let occluder = [b_screen[0] - 20.0, b_screen[1] - 20.0, 40.0, 40.0];
    let occluded = sess
        .pick_at_logical_point(b_screen[0], b_screen[1], project.revision.seq, &[occluder])
        .unwrap();
    assert_eq!(occluded, View3dGpuPickOutcome::BlockedByUiOverlay);

    // Empty top-left sky click returns SkyOrEmpty (no mutation).
    let sky = sess
        .pick_at_logical_point(4.0, 4.0, project.revision.seq, &[])
        .unwrap();
    assert_eq!(sky, View3dGpuPickOutcome::SkyOrEmpty);

    sess.close();
    assert_eq!(tracker.active_count(), 0);
}

#[test]
fn v_view3d_gizmo_preview_matches_rendered_pick_and_zoom() {
    let files = BTreeMap::from([("src/main.at".to_owned(), dusk_view3d_source(2.0))]);
    let mut view = View3dGpuSession::open_project(&files, None, 1, 960, 600, None).unwrap();
    let name = "lighthouse_b";
    view.set_scale_factor(1.5);
    view.set_highlighted_instance(Some(name)).unwrap();
    view.render_gpu_frame().unwrap();
    let original = view.screen_point_for_instance(name).unwrap();
    let old_handle = view.gizmo_axis_screen_point(GizmoAxis3d::Y).unwrap();
    // Move the object onto the camera's optical axis. Pointer queries still
    // refer to the old picture until the preview is rendered.
    view.set_instance_preview_offset(name, Vec3::new(-2.4, 0., 0.))
        .unwrap();
    assert_eq!(
        view.gizmo_axis_screen_point(GizmoAxis3d::Y),
        Some(old_handle)
    );
    view.render_gpu_frame().unwrap();
    let center = view.screen_point_for_instance(name).unwrap();
    assert!((center[0] - 320.).abs() < 0.01);
    let [x, y, w, h] = view.selection_rect(name).unwrap();
    assert!(x < center[0] && center[0] < x + w && y < center[1] && center[1] < y + h);
    let handle = view.gizmo_axis_screen_point(GizmoAxis3d::Y).unwrap();
    assert!((handle[0] - center[0]).abs() < 0.01 && handle[1] < center[1]);
    assert_eq!(view.hit_test_gizmo_3d(handle), Some(GizmoAxis3d::Y));
    assert!(matches!(
        view.pick_at_logical_point(center[0], center[1], 1, &[]).unwrap(),
        View3dGpuPickOutcome::Hit { instance_name, .. } if instance_name == name
    ));
    assert_eq!(
        view.pick_at_logical_point(original[0], original[1], 1, &[])
            .unwrap(),
        View3dGpuPickOutcome::SkyOrEmpty
    );
    view.clear_preview_offsets().unwrap();
    assert_eq!(view.screen_point_for_instance(name), Some(center));
    view.render_gpu_frame().unwrap();
    assert_eq!(view.screen_point_for_instance(name), Some(original));

    view.zoom_camera(3.).unwrap();
    assert_eq!(
        view.gizmo_axis_screen_point(GizmoAxis3d::Y),
        Some(old_handle)
    );
    let zoomed = view.render_frame_png().unwrap();
    let new_handle = view.gizmo_axis_screen_point(GizmoAxis3d::Y).unwrap();
    assert_ne!(new_handle, old_handle);
    assert_eq!(view.hit_test_gizmo_3d(new_handle), Some(GizmoAxis3d::Y));
    // Rebuilding the handles explicitly must not change the zoomed image.
    view.set_highlighted_instance(None).unwrap();
    view.set_highlighted_instance(Some(name)).unwrap();
    assert_eq!(view.render_frame_png().unwrap().sha256, zoomed.sha256);
}

#[test]
fn v_view3d_reload_keeps_navigation_until_authored_camera_changes() {
    let files = BTreeMap::from([("src/main.at".to_owned(), dusk_view3d_source(2.0))]);
    let mut view = View3dGpuSession::open_project(&files, None, 1, 640, 480, None).unwrap();
    view.orbit_camera(0.35, 0.12).unwrap();
    view.pan_camera(18., -20.).unwrap();
    view.zoom_camera(0.7).unwrap();
    view.resize(800, 400).unwrap();
    view.render_gpu_frame().unwrap();
    let edit_camera = view.camera_eye_target();
    let bounds = view.selection_rect("lighthouse_b").unwrap();
    let edited = BTreeMap::from([("src/main.at".to_owned(), dusk_view3d_source(4.0))]);
    view.reload_project(&edited, None, 2).unwrap();
    assert_eq!(view.selection_rect("lighthouse_b"), Some(bounds));
    view.render_gpu_frame().unwrap();
    assert_ne!(view.selection_rect("lighthouse_b"), Some(bounds));
    assert_eq!(view.camera_eye_target(), edit_camera);
    view.reload_project(&files, None, 3).unwrap();
    view.render_gpu_frame().unwrap();
    assert_eq!(view.camera_eye_target(), edit_camera);
    assert_eq!(view.selection_rect("lighthouse_b"), Some(bounds));

    let changed = dusk_view3d_source(2.0).replace("0.0, 4.2, 11.5", "1.0, 4.2, 12.0");
    view.reload_project(
        &BTreeMap::from([("src/main.at".to_owned(), changed)]),
        None,
        4,
    )
    .unwrap();
    assert_eq!(view.camera_eye_target().0, [1.0, 4.2, 12.0]);
}

#[test]
fn v_view3d_glb_respects_explicit_pickable_and_preserves_legacy_default() {
    let source = dusk_view3d_source(2.0)
        .replacen("pickable: true", "", 1)
        .replace("pickable: true", "pickable: false");
    let files = BTreeMap::from([("src/main.at".to_owned(), source)]);
    let model = include_bytes!("../../forge-app/assets/sky-ruins/beacon.glb");
    let assets = BTreeMap::from([
        ("assets/lighthouse_a.glb".to_owned(), model.to_vec()),
        ("assets/lighthouse_b.glb".to_owned(), model.to_vec()),
    ]);
    let mut view =
        View3dGpuSession::open_project_with_assets(&files, &assets, None, 1, 640, 360, None)
            .unwrap();
    view.render_gpu_frame().unwrap();
    let pick = |name| {
        let [x, y] = view.screen_point_for_instance(name).unwrap();
        view.pick_at_logical_point(x, y, 1, &[]).unwrap()
    };
    assert!(
        matches!(pick("lighthouse_a"), View3dGpuPickOutcome::Hit { instance_name, .. } if instance_name == "lighthouse_a")
    );
    assert_eq!(pick("lighthouse_b"), View3dGpuPickOutcome::SkyOrEmpty);
}

#[test]
fn v_view3d_edit_gpu_diff() {
    let tmp = TempDir::new().unwrap();
    let project = create_view3d_project(tmp.path(), 2.0);
    let tracker = View3dGpuOwnerTracker::new();
    let mut sess = View3dGpuSession::open_project(
        &project.source_files,
        Some(&project.source_index),
        project.revision.seq,
        480,
        320,
        Some(&tracker),
    )
    .unwrap();

    let before = sess.render_frame_png().unwrap();

    // Update only lighthouse_b scale.y from 2.0 -> 4.0, leaving lighthouse_a untouched.
    fs::write(tmp.path().join("src/main.at"), dusk_view3d_source(4.0)).unwrap();
    let updated_project = ForgeProject::open(tmp.path()).unwrap();
    sess.reload_project(
        &updated_project.source_files,
        Some(&updated_project.source_index),
        updated_project.revision.seq,
    )
    .unwrap();

    let after = sess.render_frame_png().unwrap();
    assert_ne!(before.sha256, after.sha256);
    let (mean_diff, max_diff) = compare_png(&before.png_bytes, &after.png_bytes).unwrap();
    assert!(
        mean_diff > 0.0 && max_diff > 0,
        "GPU 3D pixels must change after updating lighthouse_b scale.y"
    );

    // Confirm lighthouse_a lines in source stayed identical.
    let updated_src = updated_project.source_files["src/main.at"].as_str();
    assert!(updated_src.contains("scale: (1.0, 2.0, 1.0)"));
    assert!(updated_src.contains("scale: (1.0, 4.0, 1.0)"));

    sess.close();
    assert_eq!(tracker.active_count(), 0);
}

#[test]
fn v_view3d_fail_release() {
    let tracker = View3dGpuOwnerTracker::new();
    for round in 0..2 {
        let tmp = TempDir::new().unwrap();
        let project = create_view3d_project(tmp.path(), 2.0);
        let mut sess = View3dGpuSession::open_project(
            &project.source_files,
            Some(&project.source_index),
            project.revision.seq + round,
            320,
            240,
            Some(&tracker),
        )
        .unwrap();
        assert_eq!(tracker.active_count(), 1);
        let before = sess.render_frame_png().unwrap();

        // Inject invalid view-3d syntax; reload must fail closed while preserving valid scene.
        let mut bad_files = BTreeMap::new();
        bad_files.insert(
            "src/main.at".to_string(),
            "node DuskIsland { view-3d { primitive3d broken { kind: \"not_a_shape\" } } }".into(),
        );
        let err = sess
            .reload_project(&bad_files, None, project.revision.seq + 10)
            .unwrap_err();
        assert!(matches!(
            err,
            View3dGpuError::Compile(_) | View3dGpuError::Scene(_)
        ));

        let still_valid = sess.render_frame_png().unwrap();
        assert_eq!(before.sha256, still_valid.sha256);

        sess.close();
        assert_eq!(tracker.active_count(), 0);
    }
}
