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
        assert!(rt.overlay_ui.anchor.is_some());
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
    assert!(visible(&mut comp, &rt, expected));
    assert!(!visible(&mut comp, &rt, "studio-ai-bar"));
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
