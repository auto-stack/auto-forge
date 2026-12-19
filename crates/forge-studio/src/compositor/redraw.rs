//! The native window can sleep indefinitely when no product, widget, or job
//! needs attention. Offscreen captures and scripted frames stay synchronous.
use super::*;

const FRAME: Duration = Duration::from_nanos(1_000_000_000 / 60);
const CARET: Duration = Duration::from_millis(500);
const TIMER: Duration = Duration::from_millis(200);
const JOB_POLL: Duration = Duration::from_millis(50);

#[derive(Default)]
pub(super) struct FrameSchedule {
    next_frame: Option<Instant>,
    next_poll: Option<Instant>,
    timer_tick: Option<Instant>,
}

impl FrameSchedule {
    pub(super) fn invalidate(&mut self) {
        self.next_frame = Some(Instant::now());
    }

    pub(super) fn note_event(&mut self, event: &WindowEvent) {
        if matches!(
            event,
            WindowEvent::Resized(_)
                | WindowEvent::ScaleFactorChanged { .. }
                | WindowEvent::CursorMoved { .. }
                | WindowEvent::CursorEntered { .. }
                | WindowEvent::CursorLeft { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::Focused(_)
                | WindowEvent::ModifiersChanged(_)
                | WindowEvent::KeyboardInput {
                    is_synthetic: false,
                    ..
                }
                | WindowEvent::Ime(_)
                | WindowEvent::ThemeChanged(_)
                | WindowEvent::Occluded(false)
        ) {
            self.invalidate();
        }
    }

    // Keep timer time independent of animation dt, focus changes, and GPU stalls.
    fn elapsed(&mut self, now: Instant, running: bool) -> Option<f32> {
        let previous = self.timer_tick;
        self.timer_tick = running.then_some(now);
        previous
            .filter(|_| running)
            .map(|last| now.saturating_duration_since(last).as_secs_f32())
    }

    fn tick_timers(&mut self, now: Instant, rt: &mut StudioRuntime) {
        if let Some(dt) = self.elapsed(now, timer_active(rt)) {
            rt.tick_app_timers(dt);
        }
    }

    fn finish_frame(
        &mut self,
        start: Instant,
        follow_up: bool,
        animate: bool,
        timer: bool,
        caret: bool,
    ) {
        if timer {
            // A timer started by the just-applied command has no elapsed time yet.
            self.timer_tick.get_or_insert_with(Instant::now);
        } else {
            self.timer_tick = None;
        }
        // Anchor animation to the beginning of this frame so the render and
        // present costs do not get added to every refresh interval.
        self.next_frame = if follow_up {
            Some(start)
        } else if animate {
            Some(start + FRAME)
        } else if timer {
            Some(start + TIMER)
        } else if caret {
            Some(start + CARET)
        } else {
            None
        };
    }

    fn poll_due(&mut self, now: Instant, active: bool) -> bool {
        if !active {
            self.next_poll = None;
            return false;
        }
        if self.next_poll.is_some_and(|next| now < next) {
            return false;
        }
        self.next_poll = Some(now + JOB_POLL);
        true
    }

    fn wait(&mut self, now: Instant) -> (bool, ControlFlow) {
        let draw = self.next_frame.is_some_and(|next| now >= next);
        if draw {
            // A new deadline is set by the actual draw. A minimized window
            // that cannot present immediately must not cause a busy loop.
            self.next_frame = None;
        }
        let flow = self
            .next_frame
            .into_iter()
            .chain(self.next_poll)
            .min()
            .map_or(ControlFlow::Wait, ControlFlow::WaitUntil);
        (draw, flow)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Animation {
    Play,
    Sprite,
    Rig,
    Effects,
}

fn animation(rt: &StudioRuntime) -> Option<Animation> {
    if rt.session.dispatcher.mode == InteractionMode::Play
        && matches!(
            rt.session.live.profile,
            ProjectProfileKind::Scene2D | ProjectProfileKind::View3d
        )
    {
        Some(Animation::Play)
    } else if rt.anim_studio.modal_open && rt.anim_studio.playing {
        Some(Animation::Sprite)
    } else if rt.rig_studio.modal_open && rt.rig_studio.playing_clip {
        Some(Animation::Rig)
    } else if rt.fx_studio.fx_modal_open
        && (rt.fx_studio.fx_doc.day_night_auto || rt.fx_studio.emitter.is_some())
    {
        Some(Animation::Effects)
    } else {
        None
    }
}

fn timer_active(rt: &StudioRuntime) -> bool {
    rt.session.live.profile == ProjectProfileKind::UiWidget && rt.app_data.has_running_timers()
}

fn animate(
    rt: &mut StudioRuntime,
    last: &mut Option<Instant>,
    now: Instant,
    keys: &BTreeSet<String>,
) {
    let Some(animation) = animation(rt) else {
        *last = None;
        return;
    };
    let dt = last
        .replace(now)
        .map(|prev| now.saturating_duration_since(prev).as_secs_f32().min(0.1))
        .unwrap_or(1.0 / 60.0);
    match animation {
        Animation::Play => {
            rt.step_play_frame(dt, keys);
            return;
        }
        Animation::Sprite => rt.anim_studio.step_preview(dt),
        Animation::Rig => rt.rig_studio.step_clip(dt),
        Animation::Effects => rt.fx_studio.step_preview(dt),
    }
    rt.sync_surfaces();
}

impl StudioShell {
    fn jobs_active(&self) -> bool {
        match &self.runtime {
            Some(rt) => rt.jobs.has_active(),
            None => self.launcher_jobs.has_active(),
        }
    }
}

impl WindowedStudioApp {
    pub(super) fn close_shell(&mut self) {
        if let Some(mut shell) = self.shell.take() {
            if let Some(rt) = shell.runtime.as_mut() {
                self.schedule.tick_timers(Instant::now(), rt);
            }
            shell.close();
        }
    }

    pub(super) fn wait_for_work(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(shell), Some(window)) = (self.shell.as_mut(), self.window.as_ref()) else {
            event_loop.set_control_flow(ControlFlow::Wait);
            return;
        };

        // Background workers communicate over channels, not winit events.
        // Poll only while they are active, and draw only when they published.
        if self.schedule.poll_due(Instant::now(), shell.jobs_active()) {
            if shell.poll_background_jobs() > 0 {
                self.schedule.invalidate();
            }
            if !shell.jobs_active() {
                self.schedule.next_poll = None;
            }
        }
        let (draw, flow) = self.schedule.wait(Instant::now());
        if draw {
            window.request_redraw();
        }
        event_loop.set_control_flow(flow);
    }

    pub(super) fn draw_window(&mut self) {
        let start = Instant::now();
        self.ime.committed = None;
        let receiver = self.keyboard_receiver();
        let (Some(comp), Some(shell), Some(target), Some(blit), Some(win)) = (
            self.compositor.as_mut(),
            self.shell.as_mut(),
            self.target.as_mut(),
            self.blit.as_ref(),
            self.window.as_ref(),
        ) else {
            return;
        };
        let scale = win.scale_factor() as f32;
        let logical_cursor = if self.cursor_inside {
            mouse::Cursor::Available(iced_wgpu::core::Point::new(
                self.cursor[0] / scale,
                self.cursor[1] / scale,
            ))
        } else {
            mouse::Cursor::Unavailable
        };
        let prod_events = std::mem::take(&mut self.pending_product_events);
        let stud_events = std::mem::take(&mut self.pending_studio_events);
        let before = shell.input_context();
        // Batched events can include a focus transfer before this draw.
        comp.product_surface.focus_allowed =
            prod_events.is_empty() || receiver == ActivePointerTarget::ProductSurface;
        comp.studio_surface.focus_allowed =
            stud_events.is_empty() || receiver == ActivePointerTarget::StudioOverlay;
        if let Some(rt) = shell.runtime.as_mut() {
            self.schedule.tick_timers(start, rt);
            animate(rt, &mut self.last_play_tick, start, &self.pressed_keys);
        } else {
            self.last_play_tick = None;
        }
        comp.render_shell_frame(shell, &prod_events, &stud_events, logical_cursor);

        // SurfaceUi::update queues domain commands which run after composition.
        // Render their effects once more, even when no further input arrives.
        let product = &comp.product_surface.last_change;
        let studio = &comp.studio_surface.last_change;
        let ui_redraw = product.redraw_requested || studio.redraw_requested;
        // Keyboard confirmation of a product menu queues the selection directly
        // in the host key handler, without an Iced pointer message this frame.
        let commands = product.messages > 0
            || studio.messages > 0
            || shell.launcher_ui.pending_cmd.is_some()
            || shell.runtime.as_ref().is_some_and(|rt| {
                rt.overlay_ui.return_home_requested || rt.product_ui.pending_select.is_some()
            });
        if commands {
            shell.process_pending_commands(comp);
        }
        let changed_context = before != shell.input_context();
        if before.0.is_none() && shell.runtime.is_some() {
            shell.update_logical_size(comp.width, comp.height, scale);
        }
        let caret = match receiver {
            ActivePointerTarget::ProductSurface => comp.product_surface.caret_rect(),
            ActivePointerTarget::StudioOverlay => comp.studio_surface.caret_rect(),
            ActivePointerTarget::ViewportPick => None,
        };
        if !changed_context {
            if self.ime.allowed != caret.is_some() {
                win.set_ime_allowed(caret.is_some());
                self.ime = WindowIme {
                    allowed: caret.is_some(),
                    ..Default::default()
                };
            }
            if let Some(caret) = caret {
                win.set_ime_cursor_area(
                    winit::dpi::LogicalPosition::new(caret.x, caret.y),
                    winit::dpi::LogicalSize::new(caret.width.max(1.0), caret.height.max(1.0)),
                );
            }
        }
        let _ = target.present_frame(&comp.gpu, |view| {
            let mut encoder =
                comp.gpu
                    .device()
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("forge-studio window blit"),
                    });
            blit.blit(
                comp.gpu.device(),
                &mut encoder,
                view,
                comp.composite_target.view(),
            );
            comp.gpu.queue().submit([encoder.finish()]);
        });
        let runtime = shell.runtime.as_ref();
        self.schedule.finish_frame(
            start,
            changed_context || commands,
            ui_redraw || runtime.and_then(animation).is_some(),
            runtime.is_some_and(timer_active),
            !changed_context && caret.is_some(),
        );
        if changed_context {
            self.reset_input();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan047_static_product_sleeps_until_input_and_renders_follow_up_once() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("src")).unwrap();
        let counter = include_str!("../../../../fixtures/plan001/counter/src/front/app.at");
        fs::write(dir.path().join("src/main.at"), counter).unwrap();
        let mut rt = StudioRuntime::open(dir.path(), 800, 600).unwrap();
        let mut comp = StudioCompositor::new(800, 600, 1.0).unwrap();
        let mut schedule = FrameSchedule::default();
        for mode in [InteractionMode::Create, InteractionMode::Play] {
            rt.handle_overlay_msg(StudioOverlayMsg::SetMode(mode))
                .unwrap();
            comp.render_frame(&mut rt, &[], &[], mouse::Cursor::Unavailable);
            let start = Instant::now();
            let product = &comp.product_surface.last_change;
            schedule.finish_frame(
                start,
                product.messages > 0,
                product.redraw_requested || animation(&rt).is_some(),
                timer_active(&rt),
                product.caret.is_some(),
            );
            schedule.note_event(&WindowEvent::RedrawRequested);
            assert_eq!(
                schedule.wait(start + Duration::from_secs(60)),
                (false, ControlFlow::Wait)
            );
        }
        assert_eq!(comp.frames_rendered, 2);
        schedule.note_event(&WindowEvent::Ime(Ime::Commit("文".into())));
        schedule.note_event(&WindowEvent::Focused(true));
        let now = Instant::now();
        assert_eq!(schedule.wait(now), (true, ControlFlow::Wait));
        assert_eq!(schedule.wait(now), (false, ControlFlow::Wait));
        schedule.finish_frame(now, true, false, false, false);
        assert!(schedule.wait(now).0);
        schedule.finish_frame(now, false, false, false, false);
        assert_eq!(schedule.wait(now), (false, ControlFlow::Wait));

        rt.handle_overlay_msg(StudioOverlayMsg::SetMode(InteractionMode::Create))
            .unwrap();
        rt.anim_studio.modal_open = true;
        rt.anim_studio.playing = true;
        assert_eq!(animation(&rt), Some(Animation::Sprite));
        rt.anim_studio.modal_open = false;
        assert_eq!(animation(&rt), None);
        rt.rig_studio.modal_open = true;
        rt.rig_studio.playing_clip = true;
        let clip_start = rt.rig_studio.clip_time;
        let mut last = None;
        animate(&mut rt, &mut last, now, &BTreeSet::new());
        assert!(rt.rig_studio.clip_time > clip_start);
        rt.rig_studio.modal_open = false;
        assert_eq!(animation(&rt), None);
        rt.session.close();
    }

    #[test]
    fn plan047_preview_and_caret_use_deadlines_and_jobs_poll_without_drawing() {
        let mut schedule = FrameSchedule::default();
        let start = Instant::now();
        schedule.finish_frame(start, false, true, false, false);
        assert_eq!(
            schedule.wait(start),
            (false, ControlFlow::WaitUntil(start + FRAME))
        );
        assert!(schedule.wait(start + FRAME).0);
        schedule.finish_frame(start, false, false, false, true);
        assert_eq!(
            schedule.wait(start),
            (false, ControlFlow::WaitUntil(start + CARET))
        );
        assert!(schedule.poll_due(start, true));
        assert_eq!(
            schedule.wait(start),
            (false, ControlFlow::WaitUntil(start + JOB_POLL))
        );
        assert!(!schedule.poll_due(start + FRAME, true));
        assert!(schedule.poll_due(start + JOB_POLL, true));
        assert!(!schedule.poll_due(start + JOB_POLL, false));
        assert!(schedule.wait(start + CARET).0);
        assert_eq!(schedule.wait(start + CARET), (false, ControlFlow::Wait));
    }

    #[test]
    fn plan047_timer_survives_a_long_frame_and_excludes_paused_time() {
        let mut schedule = FrameSchedule::default();
        let start = Instant::now();
        assert_eq!(schedule.elapsed(start, true), None);
        schedule.finish_frame(start, false, false, true, true);
        assert_eq!(
            schedule.wait(start),
            (false, ControlFlow::WaitUntil(start + TIMER))
        );
        let late = start + Duration::from_millis(3750);
        assert_eq!(schedule.elapsed(late, true), Some(3.75));
        schedule.finish_frame(late, false, false, false, false);
        assert_eq!(schedule.wait(late), (false, ControlFlow::Wait));
        let resumed = late + Duration::from_secs(30);
        assert_eq!(schedule.elapsed(resumed, true), None);
        assert_eq!(
            schedule.elapsed(resumed + Duration::from_millis(250), true),
            Some(0.25)
        );
    }
}
