use forge_app::{InteractionMode, TemplateRegistry};
use forge_studio::{
    product_pick, studio_app::StudioOverlayMsg as Msg, StudioCompositor, StudioRuntime,
};
use iced_wgpu::core::{mouse, widget::Id};
use std::{fs, path::PathBuf};

fn workspace(id: &str) -> (tempfile::TempDir, StudioRuntime, StudioCompositor) {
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
    let rt = StudioRuntime::open(tmp.path(), 1024, 700).unwrap();
    let comp = StudioCompositor::new(1024, 700, 1.).unwrap();
    (tmp, rt, comp)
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
        rt.workbench.sync_hierarchy(&mut rt.session);
        let idx = rt
            .workbench
            .hierarchy_nodes
            .iter()
            .position(|n| {
                n.source_key
                    .as_ref()
                    .is_some_and(|k| !k.instance_path.is_empty())
            })
            .unwrap_or(0);
        assert!(rt.workbench.hierarchy_nodes.get(idx).is_some());
        rt.select_hierarchy_node(idx);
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
