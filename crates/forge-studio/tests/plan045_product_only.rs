use forge_app::{InteractionMode, TemplateRegistry};
use forge_studio::{
    product_pick, studio_app::StudioOverlayMsg as Msg, StudioCompositor, StudioRuntime,
};
use iced_wgpu::core::{mouse, widget::Id};
use std::{fs, path::PathBuf};

fn template_dir(id: &str) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let template = TemplateRegistry::with_builtins()
        .verify_template(id)
        .unwrap();
    for (rel, bytes) in template
        .files
        .into_iter()
        .map(|(k, v)| (k, v.into_bytes()))
        .chain(template.assets)
    {
        let dest = tmp.path().join(rel);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(dest, bytes).unwrap();
    }
    tmp
}

fn workspace(id: &str) -> (tempfile::TempDir, StudioRuntime, StudioCompositor) {
    let tmp = template_dir(id);
    let rt = StudioRuntime::open(tmp.path(), 1024, 700).unwrap();
    let comp = StudioCompositor::new(1024, 700, 1.).unwrap();
    (tmp, rt, comp)
}

#[test]
fn plan047_invalid_app_data_blocks_only_app_startup_and_preserves_the_file() {
    for id in [
        "app-workbench-mit",
        "game-2d-adventure-mit",
        "game-3d-adventure-mit",
    ] {
        let tmp = template_dir(id);
        let path = tmp.path().join("app_data.json");
        fs::write(&path, b"broken").unwrap();
        let opened = StudioRuntime::open(tmp.path(), 1024, 700);
        if id == "app-workbench-mit" {
            let error = opened.err().expect("invalid data must be reported on open");
            assert!(error.to_string().contains("app_data.json"), "{error}");
        } else {
            opened.unwrap().session.close();
        }
        assert_eq!(fs::read(path).unwrap(), b"broken");
    }
}

fn frame(comp: &mut StudioCompositor, rt: &mut StudioRuntime, name: &str) {
    comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
    if let Some(dir) = std::env::var_os("AUTOFORGE_SAVE_SCREENSHOTS_DIR") {
        let dest = PathBuf::from(dir);
        fs::create_dir_all(&dest).unwrap();
        let (png, _, _) = comp.capture_png_and_stats().unwrap();
        fs::write(dest.join(format!("{name}.png")), png).unwrap();
    }
}
fn visible(c: &mut StudioCompositor, r: &StudioRuntime, id: &'static str) -> bool {
    c.studio_surface
        .widget_bounds(&r.overlay_ui, Id::from(id))
        .is_some()
}

#[test]
fn app_timer_and_task_controls_fit_the_product_viewport() {
    let (_tmp, mut rt, mut comp) = workspace("app-workbench-mit");
    for (width, height) in [(1024, 700), (540, 520)] {
        comp.resize(width, height, 1.0).unwrap();
        frame(&mut comp, &mut rt, &format!("app-layout-{width}"));
        let controls = product_pick::components(&mut comp.product_surface, &rt);
        let clock = controls
            .iter()
            .find(|c| c.label == "#{timer.pomodoro.mmss}")
            .unwrap();
        assert!(clock.bounds.height > 72.0);
        assert!((clock.bounds.center_x() - width as f32 / 2.0).abs() < 2.0);
        let mut bounds = |id: &'static str| {
            comp.product_surface
                .widget_bounds(&rt.product_ui, Id::from(id))
                .unwrap_or_else(|| panic!("missing {id}"))
        };
        let start = bounds("product-btn-@timer:start:pomodoro:1500");
        let pause = bounds("product-btn-@timer:pause:pomodoro");
        let reset = bounds("product-btn-@timer:reset:pomodoro:1500");
        assert!(start.y >= clock.bounds.y + clock.bounds.height);
        assert!(start.x + start.width < pause.x && pause.x + pause.width < reset.x);
        assert!((start.width - reset.width).abs() < 1.0);
        assert!((pause.center_x() - width as f32 / 2.0).abs() < 2.0);
        assert!(reset.x + reset.width <= width as f32);
        let input = bounds("product-input-new_task");
        let add = bounds("product-btn-@list:add:todos:new_task:new_tag");
        let sync = bounds("product-btn-SyncNow");
        assert!(input.width > 220.0);
        if width == 540 {
            assert!(input.y + input.height < add.y);
        } else {
            assert!(input.x + input.width < add.x);
        }
        assert!(add.x + add.width < sync.x && sync.x + sync.width <= width as f32);
        if width == 1024 {
            let last = bounds("product-list-tag-2");
            assert!(last.y + last.height <= height as f32);
        }
    }
    comp.resize(1024, 700, 1.0).unwrap();
    rt.app_data.set_str("active_page", "settings");
    rt.sync_surfaces();
    frame(&mut comp, &mut rt, "app-settings");
    for option in ["All", "Focus", "Work", "Study", "Personal", "UI", "App"] {
        let id = Id::from(format!("product-select-tag_filter-{option}"));
        let bounds = comp
            .product_surface
            .widget_bounds(&rt.product_ui, id)
            .unwrap();
        assert!(bounds.x + bounds.width <= 1024. && bounds.y + bounds.height <= 700.);
    }
    rt.session.close();
}

#[test]
fn app_toolkit_does_not_reflow_or_invoke_the_button() {
    let (_tmp, mut rt, mut comp) = workspace("app-workbench-mit");
    frame(&mut comp, &mut rt, "app-default");
    assert!(!rt.overlay_drawn());
    let before = product_pick::components(&mut comp.product_surface, &rt);
    let target = before.iter().find(|c| c.tag == "button").unwrap();
    comp.route_window_right_click(
        &mut rt,
        [target.bounds.center_x(), target.bounds.center_y()],
    )
    .unwrap();
    frame(&mut comp, &mut rt, "app-toolkit");
    assert!(rt.overlay_drawn());
    for id in [
        "studio-toolkit",
        "inspector-toggle",
        "toolkit-ai",
        "toolkit-close",
    ] {
        assert!(visible(&mut comp, &rt, id), "{id}");
    }
    for id in [
        "studio-toolbar",
        "studio-ai-bar",
        "studio-inspector",
        "toolkit-animate",
        "toolkit-level",
    ] {
        assert!(!visible(&mut comp, &rt, id), "{id}");
    }
    let bounds = comp
        .studio_surface
        .widget_bounds(&rt.overlay_ui, Id::from("studio-toolkit"))
        .unwrap();
    assert!(target.bounds.intersection(&bounds).is_none());
    rt.handle_overlay_msg(Msg::ToggleInspector).unwrap();
    frame(&mut comp, &mut rt, "app-properties");
    assert!(visible(&mut comp, &rt, "studio-inspector"));
    let after = product_pick::components(&mut comp.product_surface, &rt);
    assert_eq!(
        target.bounds,
        after
            .iter()
            .find(|c| c.member == target.member)
            .unwrap()
            .bounds
    );
    rt.handle_overlay_msg(Msg::ToggleInspector).unwrap();
    rt.handle_overlay_msg(Msg::ToggleAiBar).unwrap();
    frame(&mut comp, &mut rt, "app-ai");
    assert!(visible(&mut comp, &rt, "studio-ai-bar"));
    rt.dismiss_active_modals();
    assert!(rt.session.selection.is_none() && !rt.overlay_drawn());
    assert_eq!(rt.product_events_dispatched, 0);
    rt.session.close();
}

fn scene(id: &str, label: &str, expected: &'static str) {
    let (_tmp, mut rt, mut comp) = workspace(id);
    frame(&mut comp, &mut rt, &format!("{label}-default"));
    assert!(!rt.overlay_drawn());
    let initial = comp.capture_png_and_stats().unwrap().1;
    if label == "3d" {
        let pt = comp
            .view3d
            .as_ref()
            .unwrap()
            .screen_point_for_instance("beacon_pedestal")
            .unwrap();
        comp.route_window_left_click(&mut rt, pt, false).unwrap();
        let [x, y, w, h] = rt.overlay_ui.anchor.expect("3D object bounds");
        assert!(w > 12. && h > 12. && x <= pt[0] && x + w >= pt[0] && y <= pt[1] && y + h >= pt[1]);
    } else {
        let hero = rt
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| s.instance_name == "hero")
            .unwrap();
        let center = forge_studio::canvas2d::world_to_canvas(
            hero.x,
            hero.y,
            &rt.session.viewport,
            comp.product_surface.logical_size(),
        );
        let pt = [center.x, center.y];
        comp.route_window_left_click(&mut rt, pt, false).unwrap();
        assert_eq!(rt.selected_instance_name(), Some("hero"));
    }
    rt.sync_surfaces();
    frame(&mut comp, &mut rt, &format!("{label}-toolkit"));
    assert_ne!(initial, comp.capture_png_and_stats().unwrap().1);
    // The object's projected extent, not its center, anchors the transient tools.
    let [x, y, w, h] = rt.overlay_ui.anchor.unwrap();
    let tools = comp
        .studio_surface
        .widget_bounds(&rt.overlay_ui, Id::from("studio-toolkit"))
        .unwrap();
    assert!(tools.y >= y + h || tools.y + tools.height <= y);
    assert!((tools.center_x() - (x + w * 0.5)).abs() < 2.);
    assert!(tools.x >= 0. && tools.x + tools.width <= comp.product_surface.logical_size().width);
    assert!(visible(&mut comp, &rt, expected));
    assert!(!visible(&mut comp, &rt, "studio-ai-bar"));
    if label == "2d" {
        rt.handle_overlay_msg(Msg::OpenAnimStudio).unwrap();
        frame(&mut comp, &mut rt, "sprite-animation");
        assert!(visible(&mut comp, &rt, "anim-close-btn"));
        rt.handle_overlay_msg(Msg::CloseAnimStudio).unwrap();
    } else {
        rt.handle_overlay_msg(Msg::ToggleInspector).unwrap();
        frame(&mut comp, &mut rt, "3d-transform");
        assert!(visible(&mut comp, &rt, "studio-inspector"));
        rt.handle_overlay_msg(Msg::ToggleInspector).unwrap();
        rt.handle_overlay_msg(Msg::OpenGameplay3dStudio).unwrap();
        frame(&mut comp, &mut rt, "3d-level");
        assert!(visible(&mut comp, &rt, "gameplay3d-studio-modal"));
        assert!(!visible(&mut comp, &rt, "studio-toolkit"));
        rt.handle_overlay_msg(Msg::CloseGameplay3dStudio).unwrap();
        assert_eq!(rt.selected_instance_name(), Some("beacon_pedestal"));
    }
    rt.handle_overlay_msg(Msg::SetMode(InteractionMode::Play))
        .unwrap();
    assert!(!rt.overlay_drawn());
    rt.session.close();
}

#[test]
fn sprite_tools_are_contextual() {
    scene("game-2d-adventure-mit", "2d", "toolkit-animate")
}

#[test]
fn level_tools_are_contextual() {
    scene("game-3d-adventure-mit", "3d", "toolkit-level")
}

#[test]
fn plan047_idle_frames_and_input_drafts_do_not_refresh_the_whole_workspace() {
    use agp::host::iced_surface::SurfaceUi;
    let (_tmp, mut rt, _comp) = workspace("app-workbench-mit");
    assert!(rt.workbench.files.is_empty() && rt.workbench.assets.is_empty());
    assert!(!rt.product_ui.view_tree.is_empty());
    let widgets = rt.product_ui.view_tree.as_ptr();
    let frame = rt.session.live.frame_seq;
    for _ in 0..60 {
        rt.apply_surface_messages().unwrap();
    }
    assert_eq!(rt.session.live.frame_seq, frame);
    rt.sync_surfaces();
    assert_eq!(rt.product_ui.view_tree.as_ptr(), widgets);
    assert!(rt.workbench.files.is_empty() && rt.workbench.assets.is_empty());
    rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    assert!(!rt.workbench.files.is_empty());
    let draft = "// pending changes";
    rt.overlay_ui.update(Msg::SourceEditorChanged(draft.into()));
    rt.apply_surface_messages().unwrap();
    assert_eq!(rt.workbench.editor_buffer, draft);
    assert!(rt.workbench.editor_dirty);
    rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    rt.sync_surfaces();
    rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    assert_eq!(rt.overlay_ui.workbench.editor_buffer, draft);
    assert!(rt.workbench.editor_dirty);
    rt.session.close();
}

#[test]
fn floating_commands_and_workbench_stay_inside_small_and_large_windows() {
    let (_dir, mut rt, mut comp) = workspace("app-workbench-mit");
    rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    rt.handle_overlay_msg(Msg::ToggleCommands).unwrap();
    for (width, height) in [(540, 520), (1024, 700), (1280, 800)] {
        comp.resize(width, height, 1.).unwrap();
        frame(&mut comp, &mut rt, &format!("workbench-{width}"));
        let mut bounds = |name: &'static str| {
            comp.studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from(name))
                .unwrap_or_else(|| panic!("missing {name}"))
        };
        let bar = bounds("studio-toolbar");
        let panel = bounds("studio-workbench");
        assert!(bar.x > 0. && bar.x + bar.width < width as f32);
        assert!(panel.y >= bar.y + bar.height && panel.y + panel.height <= height as f32);
        let mut last = bar.x;
        for id in [
            "return-home",
            "mode-create",
            "mode-edit",
            "mode-play",
            "action-undo",
            "action-redo",
            "workbench-toggle",
            "command-ai",
            "studio-studios-toggle",
            "export-bundle-toggle",
            "studio-settings-toggle",
        ] {
            let b = bounds(id);
            assert!(
                b.width >= 22. && b.x >= last && b.x + b.width <= bar.x + bar.width,
                "{width} {id}: {b:?} after {last} in {bar:?}"
            );
            last = b.x + b.width;
        }
    }
    rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    rt.handle_overlay_msg(Msg::ToggleExportModal).unwrap();
    // Use an isolated example path for the screenshot. No build or file write is requested.
    rt.handle_overlay_msg(Msg::ExportNameChanged("FocusFlow".into()))
        .unwrap();
    rt.handle_overlay_msg(Msg::ExportDirChanged("dist/FocusFlow".into()))
        .unwrap();
    frame(&mut comp, &mut rt, "export");
    for id in [
        "export-backend-ac",
        "export-backend-a2r",
        "export-build-btn",
        "export-close-btn",
    ] {
        assert!(visible(&mut comp, &rt, id));
    }
    rt.handle_overlay_msg(Msg::CloseExportModal).unwrap();
    assert!(!rt.overlay_drawn());
    assert_eq!(rt.product_events_dispatched, 0);
}
