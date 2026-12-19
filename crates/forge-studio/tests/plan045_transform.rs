use agp::host::iced_surface::SurfaceUi;
use forge_app::TemplateRegistry;
use forge_studio::{
    studio_app::StudioOverlayMsg as Msg, StudioCompositor, StudioRuntime, WindowClickOutcome,
};
use iced_wgpu::core::{mouse, widget::Id, Event};
use std::fs;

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
    let mut rt = StudioRuntime::open(tmp.path(), 1024, 700).unwrap();
    let mut comp = StudioCompositor::new(1024, 700, 1.).unwrap();
    comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
    (tmp, rt, comp)
}

fn click_tool(rt: &mut StudioRuntime, comp: &mut StudioCompositor, id: Id) {
    let rect = comp
        .studio_surface
        .widget_bounds(&rt.overlay_ui, id)
        .unwrap();
    let pt = rect.center();
    assert_eq!(
        comp.route_window_left_click(rt, [pt.x, pt.y], false)
            .unwrap(),
        WindowClickOutcome::StudioOverlay
    );
    let events = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    comp.render_frame(rt, &[], &events, mouse::Cursor::Available(pt));
    rt.apply_surface_messages().unwrap();
    comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
}

fn transform(
    rt: &mut StudioRuntime,
    comp: &mut StudioCompositor,
    pt: [f32; 2],
    name: &str,
    original: &str,
    invalid: &str,
    valid: &str,
) {
    let file = rt.session.project.roots.root.join("src/front/app.at");
    let before = fs::read_to_string(&file).unwrap();
    let seq = rt.session.project.revision.seq;
    comp.route_window_left_click(rt, pt, false).unwrap();
    assert_eq!(rt.selected_instance_name(), Some(name));
    comp.render_frame(rt, &[], &[], mouse::Cursor::Unavailable);
    click_tool(rt, comp, Id::from("inspector-toggle"));
    assert!(rt.overlay_ui.inspector_visible());
    let idx = rt
        .authoring
        .fields
        .iter()
        .position(|f| f.label == "position" && f.editable)
        .unwrap();
    if rt.overlay_ui.is_view3d {
        let mut y = |label: &str| {
            let i = rt
                .authoring
                .fields
                .iter()
                .position(|f| f.label == label)
                .unwrap();
            comp.studio_surface
                .widget_bounds(&rt.overlay_ui, Id::from(format!("inspector-input-{i}")))
                .unwrap()
                .y
        };
        assert!(
            y("position") < y("rotation") && y("rotation") < y("scale") && y("scale") < y("kind")
        );
    }
    assert_eq!(rt.authoring.fields[idx].draft, original);

    let apply = Id::from(format!("inspector-apply-{idx}"));
    let error = Id::from(format!("inspector-error-{idx}"));
    rt.overlay_ui
        .update(Msg::InspectorDraftChanged(idx, invalid.into()));
    rt.apply_surface_messages().unwrap();
    click_tool(rt, comp, apply.clone());
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    assert_eq!(rt.session.project.revision.seq, seq);
    assert_eq!(rt.overlay_ui.authoring.fields[idx].draft, invalid);
    assert!(comp
        .studio_surface
        .widget_bounds(&rt.overlay_ui, error.clone())
        .is_some());
    assert!(rt.session.candidate.is_none());

    rt.overlay_ui
        .update(Msg::InspectorDraftChanged(idx, valid.into()));
    rt.apply_surface_messages().unwrap();
    click_tool(rt, comp, apply);
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        before.replacen(original, valid, 1)
    );
    assert_eq!(rt.session.project.revision.seq, seq + 1);
    assert_eq!(rt.selected_instance_name(), Some(name));
    assert_eq!(rt.overlay_ui.authoring.fields[idx].value_text, valid);
    assert!(comp
        .studio_surface
        .widget_bounds(&rt.overlay_ui, error)
        .is_none());
    assert_eq!(rt.product_events_dispatched, 0);
}

#[test]
fn sprite_transform_preserves_invalid_draft_and_applies_only_the_selected_pair() {
    let (_dir, mut rt, mut comp) = workspace("game-2d-adventure-mit");
    let source = rt.session.project.roots.root.join("src/front/app.at");
    let original = fs::read_to_string(&source).unwrap();
    let hero = rt
        .product_ui
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "hero")
        .unwrap();
    let pt = forge_studio::canvas2d::world_to_canvas(
        hero.x,
        hero.y,
        &rt.session.viewport,
        comp.product_surface.logical_size(),
    );
    transform(
        &mut rt,
        &mut comp,
        [pt.x, pt.y],
        "hero",
        "(64.0, 96.0)",
        "(80.0, NaN)",
        "(80.0, 96.0)",
    );
    let hero = rt
        .product_ui
        .scene_shapes
        .iter()
        .find(|s| s.instance_name == "hero")
        .unwrap();
    assert_eq!([hero.x, hero.y], [80.0, 96.0]);
    assert!(
        !rt.authoring
            .fields
            .iter()
            .find(|f| f.label == "image")
            .unwrap()
            .editable
    );
    let edited = fs::read_to_string(&source).unwrap();
    let draft = format!("// unsaved draft\n{edited}");
    rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    let file = rt
        .workbench
        .files
        .iter()
        .position(|f| f.rel_path == "src/front/app.at")
        .unwrap();
    rt.handle_overlay_msg(Msg::SelectWorkbenchFile(file))
        .unwrap();
    rt.handle_overlay_msg(Msg::SourceEditorChanged(draft.clone()))
        .unwrap();
    rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    // Pick inside the restored sprite but outside its previous bounds.
    for (action, expected, position, pick_x) in [
        (Msg::Undo, &original, [64., 96.], 56.),
        (Msg::Redo, &edited, [80., 96.], 88.),
    ] {
        rt.handle_overlay_msg(action).unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert_eq!(&fs::read_to_string(&source).unwrap(), expected);
        let hero = rt
            .product_ui
            .scene_shapes
            .iter()
            .find(|s| s.instance_name == "hero")
            .unwrap();
        assert_eq!([hero.x, hero.y], position);
        assert_eq!(rt.topdown.as_ref().unwrap().player_pos(), position);
        assert_eq!(rt.selected_instance_name(), Some("hero"));
        let pt = forge_studio::canvas2d::world_to_canvas(
            pick_x,
            position[1],
            &rt.session.viewport,
            comp.product_surface.logical_size(),
        );
        assert_eq!(
            comp.route_window_left_click(&mut rt, [pt.x, pt.y], false)
                .unwrap(),
            WindowClickOutcome::Picked2d {
                instance: Some("hero".into())
            }
        );
        rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
        assert!(rt.workbench.editor_dirty);
        assert_eq!(rt.overlay_ui.workbench.editor_buffer, draft);
        if expected == &original {
            rt.handle_overlay_msg(Msg::SourceEditorSave).unwrap();
            assert!(rt
                .workbench
                .editor_error
                .as_deref()
                .unwrap()
                .contains("changed"));
            assert_eq!(fs::read_to_string(&source).unwrap(), original);
        }
        rt.handle_overlay_msg(Msg::ToggleWorkbench).unwrap();
    }
    rt.session.close();
}

#[test]
fn level_transform_requires_three_numbers_and_keeps_strings_unquoted_in_the_inspector() {
    let (_dir, mut rt, mut comp) = workspace("game-3d-adventure-mit");
    let name = "beacon_pedestal";
    let pt = comp
        .view3d
        .as_ref()
        .unwrap()
        .screen_point_for_instance(name)
        .unwrap();
    transform(
        &mut rt,
        &mut comp,
        pt,
        name,
        "(0.0, 1.9, -4.8)",
        "(0.5, 1.9)",
        "(0.5, 1.9, -4.8)",
    );
    assert_eq!(
        comp.view3d.as_ref().unwrap().frozen_instance_center(name),
        Some([0.5, 1.9, -4.8])
    );
    let kind = rt
        .authoring
        .fields
        .iter()
        .position(|f| f.label == "kind")
        .unwrap();
    assert_eq!(rt.authoring.fields[kind].draft, "cylinder");
    let seq = rt.session.project.revision.seq;
    click_tool(
        &mut rt,
        &mut comp,
        Id::from(format!("inspector-apply-{kind}")),
    );
    assert_eq!(rt.session.project.revision.seq, seq);
    for (action, x) in [(Msg::Undo, 0.), (Msg::Redo, 0.5)] {
        rt.handle_overlay_msg(action).unwrap();
        comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
        assert_eq!(
            comp.view3d.as_ref().unwrap().frozen_instance_center(name),
            Some([x, 1.9, -4.8])
        );
        assert_eq!(rt.selected_instance_name(), Some(name));
        let pt = comp
            .view3d
            .as_ref()
            .unwrap()
            .screen_point_for_instance(name)
            .unwrap();
        assert_eq!(
            comp.route_window_left_click(&mut rt, pt, false).unwrap(),
            WindowClickOutcome::Picked3d {
                instance: Some(name.into())
            }
        );
    }
    rt.session.close();
}
