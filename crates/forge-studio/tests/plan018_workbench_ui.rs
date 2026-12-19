use forge_studio::{StudioCompositor, StudioRuntime, StudioScriptAction};
use iced_wgpu::core::mouse;
use iced_wgpu::core::widget::Id;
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
    // Ensure a `.forge/` directory exists to verify Workbench never lists `.forge/` metadata.
    fs::create_dir_all(dir.join(".forge")).unwrap();
    fs::write(dir.join(".forge/internal.json"), "{}").unwrap();
}

fn valid_png_bytes(rgba: [u8; 4]) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba(rgba));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img)
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

#[test]
fn v_ui_multifile_tree_rename() {
    run_on_big_stack("v_ui_multifile_tree_rename", || {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("topdown");
        prepare_topdown_2d(&proj);

        let mut rt = StudioRuntime::open(&proj, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        // Toggle Workbench open; verify `.forge/` is strictly excluded from visible file tree.
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ClickOverlayButton {
                id: "workbench-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        assert!(rt.workbench.open);
        let listed: Vec<&str> = rt
            .workbench
            .files
            .iter()
            .map(|f| f.rel_path.as_str())
            .collect();
        assert!(listed.contains(&"src/main.at"));
        assert!(listed.contains(&"src/target.at"));
        assert!(!listed.iter().any(|p| p.contains(".forge")));

        // Preview cross-file rename `target::Lantern -> Beacon`.
        for (idx, act) in [
            StudioScriptAction::TypeInput {
                id: "rename-module-input".into(),
                text: "target".into(),
            },
            StudioScriptAction::TypeInput {
                id: "rename-old-input".into(),
                text: "Lantern".into(),
            },
            StudioScriptAction::TypeInput {
                id: "rename-new-input".into(),
                text: "Beacon".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "rename-preview-btn".into(),
            },
        ]
        .iter()
        .enumerate()
        {
            comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
            let t = comp
                .execute_workspace_script_step(idx + 1, act, &mut rt)
                .unwrap();
            assert!(t.error.is_none(), "step {idx} error: {:?}", t.error);
        }
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        let preview = rt
            .workbench
            .rename_preview
            .as_ref()
            .expect("rename preview staged");
        assert!(preview.affected_files.contains(&"src/main.at".to_string()));
        assert!(preview
            .affected_files
            .contains(&"src/target.at".to_string()));
        assert!(preview.reference_count >= 3);

        // Apply rename -> both files updated cleanly.
        comp.execute_workspace_script_step(
            10,
            &StudioScriptAction::ClickOverlayButton {
                id: "rename-apply-btn".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(rt.workbench.refactor_error.is_none());
        assert!(rt
            .session
            .project
            .source_files
            .get("src/main.at")
            .unwrap()
            .contains("Beacon lantern_a"));
        assert!(rt
            .session
            .project
            .source_files
            .get("src/target.at")
            .unwrap()
            .contains("node Beacon"));

        // Undo reverts both files back to `Lantern`.
        comp.execute_workspace_script_step(
            11,
            &StudioScriptAction::ClickOverlayButton {
                id: "action-undo".into(),
            },
            &mut rt,
        )
        .unwrap();
        assert!(rt
            .session
            .project
            .source_files
            .get("src/main.at")
            .unwrap()
            .contains("Lantern lantern_a"));
        assert!(rt
            .session
            .project
            .source_files
            .get("src/target.at")
            .unwrap()
            .contains("node Lantern"));

        rt.session.close();
    });
}

#[test]
fn v_ui_asset_import_swap_undo() {
    run_on_big_stack("v_ui_asset_import_swap_undo", || {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("topdown");
        prepare_topdown_2d(&proj);

        let ext_dir = tmp.path().join("external");
        fs::create_dir_all(&ext_dir).unwrap();
        let new_png_path = ext_dir.join("atlas_v2.png");
        let mesh_path = ext_dir.join("crate.mesh.json");
        let new_png_bytes = valid_png_bytes([220, 80, 40, 255]);
        let mesh_bytes = br#"{"meshes":[{"name":"crate","vertices":[[0.0,0.0,0.0]]}]}"#;
        fs::write(&new_png_path, &new_png_bytes).unwrap();
        fs::write(&mesh_path, mesh_bytes).unwrap();

        let mut rt = StudioRuntime::open(&proj, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        for (idx, act) in [
            StudioScriptAction::ClickOverlayButton {
                id: "workbench-toggle".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "workbench-tab-assets".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "asset-kind-png".into(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-source-input".into(),
                text: new_png_path.to_string_lossy().to_string(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-relpath-input".into(),
                text: "assets/atlas.png".into(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-license-input".into(),
                text: "CC0-1.0".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "asset-import-btn".into(),
            },
        ]
        .iter()
        .enumerate()
        {
            comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
            comp.execute_workspace_script_step(idx, act, &mut rt)
                .unwrap();
        }
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(
            rt.workbench.asset_error.is_none(),
            "PNG import error: {:?}",
            rt.workbench.asset_error
        );
        assert_eq!(
            rt.session.project.asset_files.get("assets/atlas.png"),
            Some(&new_png_bytes)
        );
        assert_eq!(
            rt.workbench.tracked_generations.get("assets/atlas.png"),
            Some(&1)
        );

        // Undo restores original atlas bytes cleanly and bumps live generation.
        comp.execute_workspace_script_step(
            20,
            &StudioScriptAction::ClickOverlayButton {
                id: "asset-undo-btn".into(),
            },
            &mut rt,
        )
        .unwrap();
        assert_ne!(
            rt.session.project.asset_files.get("assets/atlas.png"),
            Some(&new_png_bytes)
        );
        assert_eq!(
            rt.workbench.tracked_generations.get("assets/atlas.png"),
            Some(&2)
        );

        // Import MeshJson cleanly too.
        for (idx, act) in [
            StudioScriptAction::ClickOverlayButton {
                id: "asset-kind-mesh".into(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-source-input".into(),
                text: mesh_path.to_string_lossy().to_string(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-relpath-input".into(),
                text: "assets/crate.mesh.json".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "asset-import-btn".into(),
            },
        ]
        .iter()
        .enumerate()
        {
            comp.execute_workspace_script_step(30 + idx, act, &mut rt)
                .unwrap();
        }
        assert!(rt.workbench.asset_error.is_none());
        assert_eq!(
            rt.session
                .project
                .asset_files
                .get("assets/crate.mesh.json")
                .map(Vec::as_slice),
            Some(&mesh_bytes[..])
        );

        rt.session.close();
    });
}

#[test]
fn v_ui_workbench_error_surfaces() {
    run_on_big_stack("v_ui_workbench_error_surfaces", || {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("topdown");
        prepare_topdown_2d(&proj);

        let ext_dir = tmp.path().join("bad_inputs");
        fs::create_dir_all(&ext_dir).unwrap();
        let corrupt_png = ext_dir.join("corrupt.png");
        fs::write(&corrupt_png, b"NOT_A_PNG_SIGNATURE_PAYLOAD").unwrap();
        let good_png = ext_dir.join("good.png");
        fs::write(&good_png, valid_png_bytes([10, 200, 30, 255])).unwrap();

        let mut rt = StudioRuntime::open(&proj, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();
        let initial_rev = rt.session.project.revision.seq;

        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ClickOverlayButton {
                id: "workbench-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.execute_workspace_script_step(
            1,
            &StudioScriptAction::ClickOverlayButton {
                id: "workbench-tab-assets".into(),
            },
            &mut rt,
        )
        .unwrap();

        // 1. Corrupt PNG magic bytes
        for act in [
            StudioScriptAction::TypeInput {
                id: "asset-source-input".into(),
                text: corrupt_png.to_string_lossy().to_string(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-relpath-input".into(),
                text: "assets/corrupt.png".into(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-license-input".into(),
                text: "MIT".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "asset-import-btn".into(),
            },
        ] {
            comp.execute_workspace_script_step(2, &act, &mut rt)
                .unwrap();
        }
        assert!(
            rt.workbench
                .asset_error
                .as_deref()
                .unwrap_or("")
                .contains("PNG"),
            "Corrupt PNG must surface inline validation error, got {:?}",
            rt.workbench.asset_error
        );
        assert_eq!(rt.session.project.revision.seq, initial_rev);

        // 2. Empty license
        for act in [
            StudioScriptAction::TypeInput {
                id: "asset-source-input".into(),
                text: good_png.to_string_lossy().to_string(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-relpath-input".into(),
                text: "assets/valid.png".into(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-license-input".into(),
                text: "   ".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "asset-import-btn".into(),
            },
        ] {
            comp.execute_workspace_script_step(3, &act, &mut rt)
                .unwrap();
        }
        assert!(
            rt.workbench
                .asset_error
                .as_deref()
                .unwrap_or("")
                .contains("license"),
            "Empty license must surface inline error, got {:?}",
            rt.workbench.asset_error
        );

        // 3. Path traversal `../escape.png`
        for act in [
            StudioScriptAction::TypeInput {
                id: "asset-license-input".into(),
                text: "CC0".into(),
            },
            StudioScriptAction::TypeInput {
                id: "asset-relpath-input".into(),
                text: "../escape.png".into(),
            },
            StudioScriptAction::ClickOverlayButton {
                id: "asset-import-btn".into(),
            },
        ] {
            comp.execute_workspace_script_step(4, &act, &mut rt)
                .unwrap();
        }
        assert!(rt.workbench.asset_error.is_some());
        assert!(!tmp.path().join("escape.png").exists());
        assert_eq!(rt.session.project.revision.seq, initial_rev);
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        rt.session.close();
    });
}

#[test]
fn v_ui_workbench_play_hides_drawer() {
    run_on_big_stack("v_ui_workbench_play_hides_drawer", || {
        let tmp = TempDir::new().unwrap();
        let proj = tmp.path().join("topdown");
        prepare_topdown_2d(&proj);

        let mut rt = StudioRuntime::open(&proj, 1024, 640).unwrap();
        let mut comp = StudioCompositor::new(1024, 640, 1.0).unwrap();

        comp.execute_workspace_script_step(
            0,
            &StudioScriptAction::ClickOverlayButton {
                id: "workbench-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-workbench"))
            .is_some());

        // Enter Play mode -> overlay_drawn == false, zero UI occluders, left-side clicks reach product.
        comp.execute_workspace_script_step(
            1,
            &StudioScriptAction::ClickOverlayButton {
                id: "mode-play".into(),
            },
            &mut rt,
        )
        .unwrap();
        assert!(!rt.overlay_drawn());
        assert!(comp.overlay_occluder_rects(&rt).is_empty());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);

        let t_click = comp
            .execute_workspace_script_step(
                2,
                &StudioScriptAction::ClickProduct {
                    norm_x: 0.1,
                    norm_y: 0.4,
                    label: None,
                    event_name: Some("RouteTouch".into()),
                },
                &mut rt,
            )
            .unwrap();
        assert_eq!(t_click.receiver, "product");
        assert!(!t_click.overlay_drawn);

        // Escape returns to the clean product. Reopen the drawer explicitly.
        comp.execute_workspace_script_step(3, &StudioScriptAction::HostEscape, &mut rt)
            .unwrap();
        assert!(!rt.overlay_drawn());
        assert!(comp.overlay_occluder_rects(&rt).is_empty());
        comp.execute_workspace_script_step(
            4,
            &StudioScriptAction::ClickOverlayButton {
                id: "workbench-toggle".into(),
            },
            &mut rt,
        )
        .unwrap();
        assert!(rt.overlay_drawn());
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert!(comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from("studio-workbench"))
            .is_some());

        rt.session.close();
    });
}
