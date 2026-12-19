//! Real winit window, compositor and native event dispatch. Use synthetic input
//! directed to this window only, without moving the system cursor.
use super::*;
use winit::{event::DeviceId, platform::windows::EventLoopBuilderExtWindows};

struct Probe {
    app: WindowedStudioApp,
    checked: bool,
}

impl Probe {
    fn runtime(&self) -> &StudioRuntime {
        self.app.shell.as_ref().unwrap().runtime.as_ref().unwrap()
    }

    fn frame(&mut self, events: &ActiveEventLoop) {
        let id = self.app.window.as_ref().unwrap().id();
        self.app
            .window_event(events, id, WindowEvent::RedrawRequested);
    }

    fn click(&mut self, events: &ActiveEventLoop, center: Point, button: MouseButton) {
        let win = self.app.window.as_ref().unwrap();
        let id = win.id();
        let position =
            winit::dpi::LogicalPosition::new(center.x, center.y).to_physical(win.scale_factor());
        let device_id = DeviceId::dummy();
        self.app.window_event(
            events,
            id,
            WindowEvent::CursorMoved {
                device_id,
                position,
            },
        );
        for state in [ElementState::Pressed, ElementState::Released] {
            self.app.window_event(
                events,
                id,
                WindowEvent::MouseInput {
                    device_id,
                    state,
                    button,
                },
            );
            self.frame(events);
        }
        self.frame(events);
    }

    fn tool(&mut self, events: &ActiveEventLoop, name: &'static str) {
        let rt = self.app.shell.as_ref().unwrap().runtime.as_ref().unwrap();
        let comp = self.app.compositor.as_mut().unwrap();
        let center = comp
            .studio_surface
            .widget_bounds(&rt.overlay_ui, Id::from(name))
            .unwrap_or_else(|| panic!("missing {name}"))
            .center();
        assert!(
            comp.point_hits_overlay(rt, [center.x, center.y]),
            "click on {name} must not reach the product"
        );
        self.click(events, center, MouseButton::Left);
    }

    fn key(&mut self, events: &ActiveEventLoop, key: NamedKey) {
        assert!(self.app.handle_host_key(&Key::Named(key), true, false));
        self.frame(events);
    }
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        self.app.resumed(events);
        self.frame(events);
        assert!(!self.runtime().overlay_drawn());
        let rt = self.app.shell.as_ref().unwrap().runtime.as_ref().unwrap();
        let comp = self.app.compositor.as_mut().unwrap();
        let inc = crate::product_pick::components(&mut comp.product_surface, rt)
            .into_iter()
            .filter(|n| n.tag == "button")
            .next_back()
            .unwrap()
            .bounds
            .center();
        self.click(events, inc, MouseButton::Left);
        assert_eq!(self.runtime().product_ui.states["count"], "1");
        assert!(!self.runtime().overlay_drawn());
        self.click(events, inc, MouseButton::Right);
        assert!(self.runtime().overlay_ui.compact_tools());
        self.tool(events, "inspector-toggle");
        assert!(self.runtime().overlay_ui.inspector_visible());
        self.tool(events, "inspector-close");
        self.tool(events, "toolkit-ai");
        assert!(self.runtime().overlay_ui.ai_visible());
        self.tool(events, "ai-close");
        self.tool(events, "toolkit-close");
        assert!(!self.runtime().overlay_drawn());
        self.click(events, inc, MouseButton::Right);
        self.click(events, Point::new(450., 390.), MouseButton::Left);
        assert!(!self.runtime().overlay_drawn());
        self.key(events, NamedKey::F10);
        assert!(self.runtime().overlay_ui.command_open);
        self.key(events, NamedKey::Escape);
        assert!(!self.runtime().overlay_drawn());
        self.key(events, NamedKey::F5);
        self.click(events, inc, MouseButton::Right);
        assert_eq!(
            self.runtime().session.dispatcher.mode,
            InteractionMode::Play
        );
        assert!(!self.runtime().overlay_drawn());
        for key in [
            NamedKey::Shift,
            NamedKey::Tab,
            NamedKey::Enter,
            NamedKey::ArrowUp,
        ] {
            let key = Key::Named(key);
            for pressed in [true, false] {
                assert!(!self.app.handle_host_key(&key, pressed, false));
            }
        }
        assert_eq!(self.runtime().product_ui.states["count"], "1");
        assert_eq!(self.runtime().product_events_dispatched, 1);
        self.key(events, NamedKey::Space);
        assert!(self
            .app
            .handle_host_key(&Key::Named(NamedKey::Space), false, false));
        assert!(self.app.pressed_keys.is_empty());
        assert_eq!(self.runtime().product_ui.states["count"], "2");
        self.key(events, NamedKey::Escape);
        assert_eq!(self.runtime().product_events_dispatched, 2);
        assert_eq!(
            self.runtime().session.dispatcher.mode,
            InteractionMode::Create
        );
        self.checked = true;
        self.app.close_shell();
        events.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

#[test]
fn plan045_native_window_routes_product_toolkit_and_play_without_click_through() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("counter");
    let home = tmp.path().join("home");
    fs::create_dir_all(project.join("src")).unwrap();
    fs::write(
        project.join("src/main.at"),
        // A bound key is also the first handler. Other keys cannot fall back to it.
        include_str!("../../../../fixtures/plan001/counter/src/front/app.at")
            .replace("Inc", "Space"),
    )
    .unwrap();
    let args = StudioCliArgs::parse(
        [
            "auto-forge",
            "--home",
            home.to_str().unwrap(),
            "--project",
            project.to_str().unwrap(),
            "--width",
            "960",
            "--height",
            "550",
        ]
        .into_iter()
        .map(str::to_owned),
    )
    .unwrap();
    let mut probe = Probe {
        app: WindowedStudioApp::new(&args).unwrap(),
        checked: false,
    };
    let events = EventLoop::builder().with_any_thread(true).build().unwrap();
    events.run_app(&mut probe).unwrap();
    assert!(probe.checked);
}
