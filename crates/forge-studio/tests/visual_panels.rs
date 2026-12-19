//! Use the real hit regions and Iced button events, without script ID fallbacks.
use forge_outputs::OutputBackend;
use forge_studio::{
    product_pick, studio_app::StudioOverlayMsg as Msg, StudioCompositor, StudioRuntime,
    WindowClickOutcome,
};
use iced_wgpu::core::{mouse, widget::Id, Event, Rectangle};
use std::fs;

struct Workspace {
    comp: StudioCompositor,
    rt: StudioRuntime,
}

impl Workspace {
    fn bounds(&mut self, id: &'static str) -> Option<Rectangle> {
        self.comp
            .studio_surface
            .widget_bounds(&self.rt.overlay_ui, Id::from(id))
    }

    fn click(&mut self, id: &'static str) {
        let bounds = self.bounds(id).unwrap_or_else(|| panic!("missing {id}"));
        let size = self.comp.studio_surface.logical_size();
        assert!(
            bounds.width >= 16.
                && bounds.height >= 16.
                && bounds.x >= 0.
                && bounds.x + bounds.width <= size.width
                && bounds.y >= 0.
                && bounds.y + bounds.height <= size.height,
            "{id} outside {size:?}: {bounds:?}"
        );
        let pt = bounds.center();
        assert_eq!(
            self.comp
                .route_window_left_click(&mut self.rt, [pt.x, pt.y], false)
                .unwrap(),
            WindowClickOutcome::StudioOverlay
        );
        let messages = self.comp.studio_surface.frame(
            &mut self.rt.overlay_ui,
            &[
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ],
            mouse::Cursor::Available(pt),
        );
        assert_eq!(messages.len(), 1, "{id} should dispatch once");
        self.rt.apply_surface_messages().unwrap();
    }

    fn commands(&mut self) {
        self.rt.handle_overlay_msg(Msg::ToggleCommands).unwrap();
    }

    fn check_modal(&mut self, id: &'static str, expected_width: f32) {
        let dialog = self.bounds(id).unwrap();
        let size = self.comp.studio_surface.logical_size();
        assert!(
            (dialog.width - expected_width).abs() < 1.,
            "{id}: {dialog:?}"
        );
        assert!((dialog.center_x() - size.width / 2.).abs() < 1.);
        assert!((dialog.center_y() - size.height / 2.).abs() < 1.);
        assert!(dialog.height < size.height - 20.);
        for hidden in [
            "studio-toolbar",
            "studio-workbench",
            "studio-inspector",
            "studio-ai-bar",
        ] {
            assert!(
                self.bounds(hidden).is_none(),
                "{hidden} leaked through {id}"
            );
        }
        // The click shield must still cover the product outside the actual dialog.
        assert!(self.comp.point_hits_overlay(&self.rt, [2., 2.]));
    }
}

#[test]
fn narrow_window_isolates_dialogs_and_restores_the_selected_component() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    fs::write(
        root.path().join("src/main.at"),
        include_str!("../../../fixtures/plan001/counter/src/front/app.at"),
    )
    .unwrap();
    let mut w = Workspace {
        comp: StudioCompositor::new(540, 520, 1.).unwrap(),
        rt: StudioRuntime::open(root.path(), 540, 520).unwrap(),
    };
    w.comp
        .render_frame(&mut w.rt, &[], &[], mouse::Cursor::Unavailable);
    let button = product_pick::components(&mut w.comp.product_surface, &w.rt)
        .into_iter()
        .find(|node| node.tag == "button")
        .unwrap()
        .bounds
        .center();
    w.comp
        .route_window_right_click(&mut w.rt, [button.x, button.y])
        .unwrap();
    w.click("inspector-toggle");
    assert!(w.bounds("studio-inspector").is_some());
    w.commands();
    w.click("workbench-toggle");
    assert!(w.bounds("studio-workbench").is_some());
    assert!(w.bounds("studio-inspector").is_none());

    w.commands();
    w.click("export-bundle-toggle");
    w.check_modal("studio-export-modal", 472.);
    // Show a reproducible example instead of the temporary workspace path.
    w.rt.handle_overlay_msg(Msg::ExportNameChanged("Counter".into()))
        .unwrap();
    w.rt.handle_overlay_msg(Msg::ExportDirChanged("dist/Counter".into()))
        .unwrap();
    if let Some(dir) = std::env::var_os("AUTOFORGE_SAVE_SCREENSHOTS_DIR") {
        w.comp
            .render_frame(&mut w.rt, &[], &[], mouse::Cursor::Unavailable);
        let png = w.comp.capture_png_and_stats().unwrap().0;
        fs::create_dir_all(&dir).unwrap();
        fs::write(std::path::PathBuf::from(dir).join("export-540.png"), png).unwrap();
    }
    w.click("export-backend-ac");
    assert_eq!(w.rt.export_modal.backend, OutputBackend::Ac);
    w.click("export-backend-a2r");
    assert_eq!(w.rt.export_modal.backend, OutputBackend::A2r);
    w.click("export-close-btn");
    assert!(!w.rt.export_modal.open);
    assert!(w.bounds("studio-workbench").is_some());

    w.commands();
    w.click("studio-settings-toggle");
    w.check_modal("studio-settings-modal", 510.);
    w.click("studio-settings-close");
    w.click("workbench-close");
    assert!(w.bounds("studio-inspector").is_some());
    w.click("inspector-close");
    w.click("toolkit-ai");
    w.commands();
    w.click("studio-settings-toggle");
    w.check_modal("studio-settings-modal", 510.);
    w.click("studio-settings-close");
    assert!(w.bounds("studio-ai-bar").is_some());
    w.click("ai-close");
    w.click("toolkit-close");
    assert!(!w.rt.overlay_drawn());
    assert_eq!(w.rt.product_events_dispatched, 0);
    w.rt.session.close();
}

#[test]
fn compact_3d_level_tool_and_wrapped_commands_receive_pointer_clicks() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("src")).unwrap();
    fs::write(
        root.path().join("src/main.at"),
        r#"node TestScene {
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
        primitive3d tower {
            kind: "box"
            position: (0.0, 0.0, 0.0)
            color: (0.95, 0.55, 0.2)
            pickable: true
        }
    }
}"#,
    )
    .unwrap();
    let mut w = Workspace {
        comp: StudioCompositor::new(390, 520, 1.).unwrap(),
        rt: StudioRuntime::open(root.path(), 390, 520).unwrap(),
    };
    w.comp
        .render_frame(&mut w.rt, &[], &[], mouse::Cursor::Unavailable);
    let pt = w
        .comp
        .view3d
        .as_ref()
        .unwrap()
        .screen_point_for_instance("tower")
        .unwrap();
    w.comp
        .route_window_left_click(&mut w.rt, pt, false)
        .unwrap();
    assert_eq!(w.rt.selected_instance_name(), Some("tower"));
    w.click("toolkit-level");
    w.check_modal("gameplay3d-studio-modal", 370.);
    w.click("gp3d-atmo-night");
    assert_eq!(
        w.rt.gameplay3d_studio.doc.atmosphere,
        forge_runtime::Atmosphere3dPreset::Night
    );
    w.click("close-gameplay3d-studio");
    assert_eq!(w.rt.selected_instance_name(), Some("tower"));
    w.click("toolkit-close");
    w.commands();
    let settings = w.bounds("studio-settings-toggle").unwrap();
    let home = w.bounds("return-home").unwrap();
    assert!(settings.y >= home.y + home.height);
    w.click("studio-settings-toggle");
    w.check_modal("studio-settings-modal", 370.);
    w.click("studio-settings-close");
    assert!(!w.rt.overlay_drawn());
    assert_eq!(w.rt.product_events_dispatched, 0);
    w.rt.session.close();
}
