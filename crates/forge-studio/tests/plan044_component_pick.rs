use forge_studio::studio_app::StudioOverlayMsg;
use forge_studio::{product_pick, StudioCompositor, StudioRuntime, WindowClickOutcome};
use iced_wgpu::core::{mouse, Event, Point};
use std::fs;

#[test]
fn real_layout_distinguishes_duplicate_buttons_and_blank_space() {
    let tmp = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("src")).unwrap();
    let file = tmp.path().join("src/main.at");
    fs::write(
        &file,
        r#"widget App {
    msg { Inc }
    model { var count int = 0 }
    view {
        col {
            text "Counter"
            row {
                button "Add" { onclick: .Inc }
                button "Add" { onclick: .Inc }
            }
        }
    }
    on {
        .Inc -> { .count += 1 }
    }
}
"#,
    )
    .unwrap();
    let mut rt = StudioRuntime::open(tmp.path(), 1280, 800).unwrap();
    let mut comp = StudioCompositor::new(1280, 800, 1.25).unwrap();
    comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
    let all = product_pick::components(&mut comp.product_surface, &rt);
    let buttons = all.iter().filter(|h| h.tag == "button").collect::<Vec<_>>();
    assert_eq!(buttons.len(), 2);
    assert_ne!(buttons[0].member, buttons[1].member);
    let r = buttons[1].bounds;
    let pt = [r.center_x(), r.center_y()];
    assert!(matches!(
        comp.route_window_left_click(&mut rt, pt, true).unwrap(),
        WindowClickOutcome::PickedUi { selected: Some(_) }
    ));
    assert_eq!(
        rt.session
            .selection
            .as_ref()
            .unwrap()
            .source_key
            .as_ref()
            .unwrap()
            .member_path,
        buttons[1].member
    );
    assert_eq!(rt.product_events_dispatched, 0);
    assert_eq!(rt.product_ui.states.get("count").unwrap(), "0");
    let blank = [500., 420.];
    comp.route_window_left_click(&mut rt, blank, false).unwrap();
    assert!(rt.session.selection.is_none());
    assert_eq!(
        comp.route_window_left_click(&mut rt, pt, false).unwrap(),
        WindowClickOutcome::ProductSurface
    );
    let events = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    comp.render_frame(
        &mut rt,
        &events,
        &[],
        mouse::Cursor::Available(Point::new(pt[0], pt[1])),
    );
    rt.apply_surface_messages().unwrap();
    assert_eq!(rt.product_events_dispatched, 1);
    assert_eq!(rt.product_ui.states.get("count").unwrap(), "1");
    assert!(rt.session.selection.is_none());
    comp.route_window_left_click(&mut rt, pt, true).unwrap();
    let index = rt
        .authoring
        .fields
        .iter()
        .position(|f| f.key.member_path == buttons[1].member && f.editable)
        .expect("selected label");
    rt.handle_overlay_msg(StudioOverlayMsg::InspectorDraftChanged(index, "123".into()))
        .unwrap();
    rt.handle_overlay_msg(StudioOverlayMsg::ApplyInspectorField(index))
        .unwrap();
    let src = fs::read_to_string(file).unwrap();
    assert!(src.find("button \"Add\"").unwrap() < src.find("button \"123\"").unwrap());
    rt.session.close();
}
