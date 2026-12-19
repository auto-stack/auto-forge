use forge_app::TemplateRegistry;
use forge_studio::{product_pick, StudioCompositor, StudioRuntime, WindowClickOutcome};
use iced_wgpu::core::{mouse, widget::Id, Event, Point};
use std::fs;

fn product_click(comp: &mut StudioCompositor, rt: &mut StudioRuntime, point: Point) {
    assert_eq!(
        comp.route_window_left_click(rt, [point.x, point.y], false)
            .unwrap(),
        WindowClickOutcome::ProductSurface,
    );
    for event in [
        mouse::Event::ButtonPressed(mouse::Button::Left),
        mouse::Event::ButtonReleased(mouse::Button::Left),
    ] {
        comp.render_frame(
            rt,
            &[Event::Mouse(event)],
            &[],
            mouse::Cursor::Available(point),
        );
        rt.apply_surface_messages().unwrap();
    }
}

#[test]
fn open_product_select_owns_the_click_over_passive_text() {
    let tmp = tempfile::tempdir().unwrap();
    let template = TemplateRegistry::with_builtins()
        .verify_template("app-workbench-mit")
        .unwrap();
    for (rel, bytes) in template
        .files
        .into_iter()
        .map(|(name, text)| (name, text.into_bytes()))
        .chain(template.assets)
    {
        let path = tmp.path().join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    let mut rt = StudioRuntime::open(tmp.path(), 1024, 700).unwrap();
    let mut comp = StudioCompositor::new(1024, 700, 1.).unwrap();
    comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
    let trigger = comp
        .product_surface
        .widget_bounds(&rt.product_ui, Id::from("product-select-new_tag-Focus"))
        .unwrap()
        .center();
    let summary = product_pick::components(&mut comp.product_surface, &rt)
        .into_iter()
        .find(|item| item.tag == "text" && item.label.contains("tasks completed"))
        .unwrap();
    let initial = comp.capture_png_and_stats().unwrap().1;
    product_click(&mut comp, &mut rt, trigger);
    let (png, menu_frame, _) = comp.capture_png_and_stats().unwrap();
    assert_ne!(initial, menu_frame);
    if let Some(dir) = std::env::var_os("AUTOFORGE_SAVE_SCREENSHOTS_DIR") {
        fs::create_dir_all(&dir).unwrap();
        fs::write(std::path::PathBuf::from(dir).join("app-tag-menu.png"), png).unwrap();
    }
    assert_eq!(rt.product_events_dispatched, 0);
    let option_id = Id::from("product-option-new_tag-UI");
    let item = comp
        .product_surface
        .widget_bounds(&rt.product_ui, option_id.clone())
        .unwrap();
    let overlap = item
        .intersection(&summary.bounds)
        .expect("menu overlaps the text")
        .center();
    product_click(&mut comp, &mut rt, overlap);
    assert_eq!(rt.app_data.get_str("new_tag"), Some("UI"));
    assert_eq!(rt.product_events_dispatched, 1);
    assert!(!rt.overlay_drawn());
    assert!(comp
        .product_surface
        .widget_bounds(&rt.product_ui, option_id.clone())
        .is_none());

    // Dismissal on empty space must not activate another product action.
    product_click(&mut comp, &mut rt, trigger);
    assert!(comp
        .product_surface
        .widget_bounds(&rt.product_ui, option_id.clone())
        .is_some());
    product_click(&mut comp, &mut rt, Point::new(5., 5.));
    assert!(comp
        .product_surface
        .widget_bounds(&rt.product_ui, option_id)
        .is_none());
    assert_eq!(rt.product_events_dispatched, 1);
    assert!(matches!(
        comp.route_window_left_click(&mut rt, [overlap.x, overlap.y], false)
            .unwrap(),
        WindowClickOutcome::PickedUi { selected: Some(_) }
    ));
    comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
    assert!(comp
        .studio_surface
        .widget_bounds(&rt.overlay_ui, Id::from("studio-toolkit"))
        .is_some());
    rt.session.close();
}
