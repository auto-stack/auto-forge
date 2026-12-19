//! Native input belongs either to the product's Iced surface or to gameplay.
use iced_wgpu::core::{input_method, keyboard, Event, Rectangle};
use std::collections::HashSet;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::Window;

#[derive(Default)]
pub(super) struct WidgetInput {
    modifiers: ModifiersState,
    unfocused: bool,
    caret: Option<Rectangle>,
}

impl WidgetInput {
    /// Returns true for all widget input, including synthetic keys discarded by
    /// iced_winit. Those must never fall through to game shortcuts.
    pub(super) fn route(
        &mut self,
        event: &WindowEvent,
        scale: f32,
        pending: &mut Vec<Event>,
    ) -> bool {
        match event {
            WindowEvent::Focused(focused) => {
                self.unfocused = !focused;
                if !focused {
                    self.modifiers = ModifiersState::empty();
                    pending.push(Event::Keyboard(keyboard::Event::ModifiersChanged(
                        keyboard::Modifiers::empty(),
                    )));
                    pending.push(Event::InputMethod(input_method::Event::Closed));
                }
            }
            WindowEvent::ModifiersChanged(_)
            | WindowEvent::KeyboardInput { .. }
            | WindowEvent::Ime(_)
                if self.unfocused =>
            {
                return true
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::Ime(_)
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorEntered { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::Touch(_) => {}
            _ => return false,
        }
        if let Some(event) =
            iced_winit::conversion::window_event(event.clone(), scale, self.modifiers)
        {
            pending.push(event);
        }
        true
    }

    pub(super) fn sync_ime(&mut self, window: &Window, caret: Option<Rectangle>) {
        let caret = caret.filter(|_| !self.unfocused);
        if self.caret == caret {
            return;
        }
        if self.caret.is_some() != caret.is_some() {
            window.set_ime_allowed(caret.is_some());
        }
        if let Some(rect) = caret {
            window.set_ime_cursor_area(
                winit::dpi::LogicalPosition::new(rect.x, rect.y),
                winit::dpi::LogicalSize::new(rect.width.max(1.0), rect.height.max(1.0)),
            );
        }
        self.caret = caret;
    }
}

/// Only the frame loop advances gameplay. The event loop maintains a snapshot
/// and reports non-repeated presses for one-shot commands like Restart.
pub(super) fn update_game_keys(
    held: &mut HashSet<String>,
    key: &Key,
    state: ElementState,
    repeat: bool,
    synthetic: bool,
) -> bool {
    let token = match key {
        Key::Character(c) if c == " " => "space".into(),
        Key::Character(c) => c.to_ascii_lowercase(),
        Key::Named(NamedKey::ArrowUp) => "arrowup".into(),
        Key::Named(NamedKey::ArrowDown) => "arrowdown".into(),
        Key::Named(NamedKey::ArrowLeft) => "arrowleft".into(),
        Key::Named(NamedKey::ArrowRight) => "arrowright".into(),
        Key::Named(NamedKey::Escape) => "escape".into(),
        Key::Named(NamedKey::Space) => "space".into(),
        Key::Named(NamedKey::Enter) => "enter".into(),
        Key::Named(NamedKey::F3) => "f3".into(),
        _ => return false,
    };
    if state == ElementState::Released {
        held.remove(&token);
        return false;
    }
    !synthetic && !repeat && held.insert(token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::mouse;
    use winit::event::{DeviceId, Ime, MouseScrollDelta, TouchPhase};

    #[test]
    fn plan044_widget_ime_scroll_and_focus_events() {
        let mut input = WidgetInput::default();
        let mut events = Vec::new();
        for event in [
            WindowEvent::Ime(Ime::Enabled),
            WindowEvent::Ime(Ime::Preedit("zhong".into(), Some((2, 4)))),
            WindowEvent::Ime(Ime::Commit("中文".into())),
            WindowEvent::MouseWheel {
                device_id: DeviceId::dummy(),
                delta: MouseScrollDelta::LineDelta(1.0, -2.0),
                phase: TouchPhase::Moved,
            },
            WindowEvent::ModifiersChanged(ModifiersState::CONTROL.into()),
        ] {
            assert!(input.route(&event, 1.5, &mut events));
        }
        assert_eq!(events[0], Event::InputMethod(input_method::Event::Opened));
        assert_eq!(
            events[1],
            Event::InputMethod(input_method::Event::Preedit("zhong".into(), Some(2..4)))
        );
        assert_eq!(
            events[2],
            Event::InputMethod(input_method::Event::Commit("中文".into()))
        );
        assert_eq!(
            events[3],
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 1.0, y: -2.0 },
            })
        );
        assert_eq!(
            events[4],
            Event::Keyboard(keyboard::Event::ModifiersChanged(keyboard::Modifiers::CTRL))
        );
        input.route(&WindowEvent::Focused(false), 1.5, &mut events);
        assert!(input.modifiers.is_empty());
        let before = events.len();
        input.route(
            &WindowEvent::Ime(Ime::Commit("late".into())),
            1.5,
            &mut events,
        );
        assert_eq!(events.len(), before);
        assert!(!input.route(&WindowEvent::RedrawRequested, 1.5, &mut events));
    }

    #[test]
    fn plan044_named_and_rebound_keys_release_without_extra_press() {
        use agp::input2d::{InputBinding, InputState2D};
        use ElementState::{Pressed, Released};
        let mut held = HashSet::new();
        for (key, expected) in [(NamedKey::Space, "space"), (NamedKey::ArrowUp, "arrowup")] {
            let key = Key::Named(key);
            assert!(update_game_keys(&mut held, &key, Pressed, false, false));
            assert!(held.contains(expected));
            assert!(!update_game_keys(&mut held, &key, Pressed, true, false));
            assert!(!update_game_keys(&mut held, &key, Released, false, false));
            assert!(held.is_empty());
        }
        let mut fx = crate::ColdFxRuntime {
            fx_doc: None,
            emitter: None,
            input_state: InputState2D::default(),
        };
        fx.input_state.map.rebind_action(
            "move_right",
            vec![InputBinding::Key {
                code: "KeyK".into(),
            }],
        );
        let k = Key::Character("K".into());
        assert!(!update_game_keys(&mut held, &k, Pressed, false, true));
        assert!(update_game_keys(&mut held, &k, Pressed, false, false));
        assert_eq!(fx.eval_move_axes(&held, 0.016), [1.0, 0.0]);
        update_game_keys(&mut held, &k, Released, false, false);
        assert_eq!(fx.eval_move_axes(&held, 0.016), [0.0, 0.0]);
    }
}
