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

    fn move_to(&mut self, events: &ActiveEventLoop, center: Point) {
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
    }

    fn button(&mut self, events: &ActiveEventLoop, button: MouseButton, state: ElementState) {
        let id = self.app.window.as_ref().unwrap().id();
        self.app.window_event(
            events,
            id,
            WindowEvent::MouseInput {
                device_id: DeviceId::dummy(),
                state,
                button,
            },
        );
        self.frame(events);
    }

    fn click(&mut self, events: &ActiveEventLoop, center: Point, button: MouseButton) {
        self.move_to(events, center);
        self.button(events, button, ElementState::Pressed);
        self.button(events, button, ElementState::Released);
        self.frame(events);
    }

    fn viewport(&self) -> &View3dGpuSession {
        self.app
            .compositor
            .as_ref()
            .unwrap()
            .view3d
            .as_ref()
            .unwrap()
    }

    fn exercise_level(&mut self, events: &ActiveEventLoop) {
        // Reuse this process's one native event loop when switching projects.
        let tmp = tempfile::tempdir().unwrap();
        let spec = forge_app::TemplateRegistry::with_builtins()
            .verify_template("game-3d-adventure-mit")
            .unwrap();
        for (name, data) in spec
            .files
            .into_iter()
            .map(|(k, v)| (k, v.into_bytes()))
            .chain(spec.assets)
        {
            let file = tmp.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, data).unwrap();
        }
        self.app.reset_input();
        self.app
            .shell
            .as_mut()
            .unwrap()
            .open_project_workspace(tmp.path(), self.app.compositor.as_mut().unwrap())
            .unwrap();
        self.frame(events);
        let stone = "beacon_pedestal";
        assert!(!self.runtime().overlay_drawn());
        let [x, y] = self.viewport().screen_point_for_instance(stone).unwrap();
        self.click(events, Point::new(x, y), MouseButton::Left);
        assert_eq!(self.runtime().selected_instance_name(), Some(stone));
        for (open, close) in [
            ("inspector-toggle", "inspector-close"),
            ("toolkit-ai", "ai-close"),
            ("toolkit-level", "close-gameplay3d-studio"),
        ] {
            assert!(self.runtime().overlay_ui.compact_tools());
            self.tool(events, open);
            assert!(!self.runtime().overlay_ui.compact_tools());
            assert_eq!(self.runtime().selected_instance_name(), Some(stone));
            self.tool(events, close);
        }
        let camera = self.viewport().camera_eye_target();
        self.move_to(events, Point::new(160., 125.));
        self.button(events, MouseButton::Right, ElementState::Pressed);
        self.move_to(events, Point::new(190., 140.));
        self.button(events, MouseButton::Right, ElementState::Released);
        let edited_camera = self.viewport().camera_eye_target();
        assert_ne!(camera, edited_camera);
        assert_eq!(self.runtime().selected_instance_name(), Some(stone));
        assert!(self.runtime().overlay_ui.compact_tools());
        self.key(events, NamedKey::F10);
        self.tool(events, "mode-edit");
        let [x, y] = self
            .viewport()
            .gizmo_axis_screen_point(GizmoAxis3d::X)
            .unwrap();
        let seq = self.runtime().session.project.revision.seq;
        self.move_to(events, Point::new(x, y));
        self.button(events, MouseButton::Left, ElementState::Pressed);
        assert!(self.app.active_gizmo_3d.is_some());
        self.button(events, MouseButton::Left, ElementState::Released);
        assert_eq!(self.runtime().session.project.revision.seq, seq);
        assert!(self.runtime().overlay_ui.surface_error.is_none());
        self.tool(events, "toolkit-close");
        assert!(!self.runtime().overlay_drawn());
        self.key(events, NamedKey::F5);
        self.frame(events);
        assert!(!self.runtime().overlay_drawn());
        assert_eq!(
            self.runtime().session.dispatcher.mode,
            InteractionMode::Play
        );
        self.key(events, NamedKey::Escape);
        assert_eq!(self.viewport().camera_eye_target(), edited_camera);
        assert!(!self.runtime().overlay_drawn());
        self.app.close_shell();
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
            .rfind(|n| n.tag == "button")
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
        self.exercise_level(events);
        self.checked = true;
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
