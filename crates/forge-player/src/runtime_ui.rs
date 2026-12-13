//! Windowed (`winit` + `wgpu`) and offscreen (`--smoke-frames`) GPU presentation
//! for cold AC / A2R standalone bundles (`WidgetApp`, `Topdown2d`, `Scene3d`).

use crate::{
    check_non_blank_png, ColdRuntime, OutputBackend, PlayerError, PlayerSmokeReport, ProductShape,
    SCENE3D_DEFAULT_EYE, SCENE3D_DEFAULT_PIXELS,
};
use agp::host::iced_surface::{IcedSurface, SurfaceElement, SurfaceUi};
use agp::renderer::capture::capture_png;
use agp::renderer::composition::FullScreenBlit;
use agp::renderer::{GpuDevice, OffscreenTarget, WindowTarget};
use autographics_auto_driver::authoring::document::Layer;
use autographics_auto_driver::authoring::gfx_host_arms::HostRow;
use iced::widget::{button, canvas, column, container, row, text, Canvas};
use iced::{mouse, Alignment, Border, Color, Length, Point, Rectangle, Size};
use iced_wgpu::core::widget::Id;
use iced_wgpu::core::Event;
use iced_wgpu::wgpu;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

#[derive(Clone, Debug)]
pub enum PlayerUiMsg {
    TriggerHandler(String),
}

pub struct PlayerIcedUi {
    pub product_name: String,
    pub backend: OutputBackend,
    pub is_topdown: bool,
    pub texts: Vec<String>,
    pub handlers: Vec<String>,
    pub rows: Vec<HostRow>,
    pub tick_world: Option<[f32; 2]>,
    pub pending_dispatches: Vec<String>,
}

impl SurfaceUi for PlayerIcedUi {
    type Message = PlayerUiMsg;

    fn view(&self) -> SurfaceElement<'_, Self::Message> {
        let backend_label = match self.backend {
            OutputBackend::Ac => "AC Native",
            OutputBackend::A2r => "A2R Native",
            OutputBackend::Av => "AV",
        };
        if self.is_topdown {
            let world_label = self
                .tick_world
                .map(|p| format!("Scout ({:.2}, {:.2})", p[0], p[1]))
                .unwrap_or_else(|| format!("Entities: {}", self.rows.len()));
            let hud = container(
                row![
                    text(format!("{} · {backend_label}", self.product_name)).size(15),
                    text(world_label).size(13),
                    text("WASD / Arrows to move · Esc to quit").size(12),
                ]
                .spacing(16)
                .align_y(Alignment::Center),
            )
            .padding(10)
            .width(Length::Fill)
            .style(|_| iced::widget::container::Style {
                background: Some(iced::Background::Color(Color::from_rgb(0.08, 0.11, 0.18))),
                text_color: Some(Color::WHITE),
                ..Default::default()
            });

            return column![
                hud,
                container(
                    Canvas::new(PlayerCanvas2d {
                        rows: self.rows.clone(),
                    })
                    .width(Length::Fill)
                    .height(Length::Fill),
                )
                .width(Length::Fill)
                .height(Length::Fill),
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        }

        let header = container(
            row![
                text(&self.product_name).size(22),
                text(format!("{backend_label} · Cold Native Executable")).size(14),
            ]
            .spacing(16)
            .align_y(Alignment::Center),
        )
        .padding(16)
        .width(Length::Fill)
        .style(|_| iced::widget::container::Style {
            background: Some(iced::Background::Color(Color::from_rgb(0.14, 0.34, 0.68))),
            text_color: Some(Color::WHITE),
            border: Border {
                color: Color::from_rgb(0.84, 0.89, 0.97),
                width: 1.5,
                radius: 8.0.into(),
            },
            ..Default::default()
        });

        let text_body = if self.texts.is_empty() {
            "(ready)".to_string()
        } else {
            self.texts.join("  |  ")
        };

        let card = container(
            column![
                text("Live Product Output").size(14),
                text(text_body).size(18)
            ]
            .spacing(8),
        )
        .id(Id::from("player-texts"))
        .padding(18)
        .width(Length::Fill)
        .style(|_| iced::widget::container::Style {
            background: Some(iced::Background::Color(Color::from_rgb(0.95, 0.96, 0.99))),
            text_color: Some(Color::from_rgb(0.10, 0.13, 0.20)),
            border: Border {
                color: Color::from_rgb(0.75, 0.80, 0.88),
                width: 1.5,
                radius: 8.0.into(),
            },
            ..Default::default()
        });

        let mut btn_row = row![].spacing(10);
        for h in &self.handlers {
            btn_row = btn_row.push(
                button(text(h.as_str()).size(14)).on_press(PlayerUiMsg::TriggerHandler(h.clone())),
            );
        }

        container(column![header, card, btn_row].spacing(16))
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn update(&mut self, message: Self::Message) {
        match message {
            PlayerUiMsg::TriggerHandler(msg) => {
                self.pending_dispatches.push(msg);
            }
        }
    }

    fn background(&self) -> Color {
        if self.is_topdown {
            Color::from_rgb(0.06, 0.08, 0.12)
        } else {
            Color::from_rgb(0.10, 0.12, 0.17)
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

struct PlayerCanvas2d {
    rows: Vec<HostRow>,
}

impl<M> canvas::Program<M, iced::Theme, iced_wgpu::Renderer> for PlayerCanvas2d {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced_wgpu::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry<iced_wgpu::Renderer>> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(
            Point::ORIGIN,
            bounds.size(),
            Color::from_rgb(0.06, 0.08, 0.13),
        );

        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for row in self.rows.iter().filter(|r| r.visible) {
            min_x = min_x.min(row.world[0] - row.half[0]);
            max_x = max_x.max(row.world[0] + row.half[0]);
            min_y = min_y.min(row.world[1] - row.half[1]);
            max_y = max_y.max(row.world[1] + row.half[1]);
        }

        let (pan_x, pan_y, zoom) = if min_x.is_finite() {
            let span_x = (max_x - min_x).max(0.5);
            let span_y = (max_y - min_y).max(0.5);
            let z = ((bounds.width / span_x).min(bounds.height / span_y) * 0.72).clamp(1.0, 96.0);
            ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5, z)
        } else {
            (0.0, 0.0, 24.0)
        };

        let grid_step = (zoom * 1.0).max(20.0);
        let grid_stroke = canvas::Stroke::default()
            .with_color(Color::from_rgba(0.32, 0.44, 0.62, 0.22))
            .with_width(1.0);
        let mut gx = (bounds.width * 0.5) % grid_step;
        while gx < bounds.width {
            frame.stroke(
                &canvas::Path::line(Point::new(gx, 0.0), Point::new(gx, bounds.height)),
                grid_stroke,
            );
            gx += grid_step;
        }
        let mut gy = (bounds.height * 0.5) % grid_step;
        while gy < bounds.height {
            frame.stroke(
                &canvas::Path::line(Point::new(0.0, gy), Point::new(bounds.width, gy)),
                grid_stroke,
            );
            gy += grid_step;
        }

        for row in self.rows.iter().filter(|r| r.visible) {
            let cx = bounds.width * 0.5 + (row.world[0] - pan_x) * zoom;
            let cy = bounds.height * 0.5 - (row.world[1] - pan_y) * zoom;
            let w_px = (row.half[0] * 2.0 * zoom).max(10.0);
            let h_px = (row.half[1] * 2.0 * zoom).max(10.0);
            let color = if row.ordinal == 1 {
                Color::from_rgb(0.98, 0.80, 0.22)
            } else if matches!(row.layer, Layer::RenderOnly) {
                Color::from_rgb(0.28, 0.78, 0.94)
            } else {
                Color::from_rgb(0.38, 0.54, 0.84)
            };
            frame.fill_rectangle(
                Point::new(cx - w_px * 0.5, cy - h_px * 0.5),
                Size::new(w_px, h_px),
                color,
            );
        }

        vec![frame.into_geometry()]
    }
}

pub fn check_non_blank_rgba(label: &str, raw: &[u8]) -> Result<(), PlayerError> {
    if raw.len() < 8 {
        return Err(PlayerError::Runtime(format!("{label}: empty pixel buffer")));
    }
    let first = &raw[..4];
    let has_variance = raw
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px.as_slice() != first);
    if !has_variance {
        return Err(PlayerError::Runtime(format!(
            "{label}: GPU rendered uniform/blank solid frame"
        )));
    }
    Ok(())
}

pub(crate) struct OffscreenSmokeSpec {
    pub product_name: String,
    pub backend: OutputBackend,
    pub shape: ProductShape,
    pub asset_licenses: BTreeMap<String, String>,
    pub frames: u32,
    pub width: u32,
    pub height: u32,
}

pub(crate) fn run_offscreen_smoke_frames(
    spec: OffscreenSmokeSpec,
    mut runtime: ColdRuntime,
    smoke_out: &Path,
) -> Result<PlayerSmokeReport, PlayerError> {
    let OffscreenSmokeSpec {
        product_name,
        backend,
        shape,
        asset_licenses,
        frames,
        width,
        height,
    } = spec;
    let n = frames.max(1);
    let mut events_dispatched = Vec::new();
    let (texts, tick_world, png_bytes, rgba_raw) = match &mut runtime {
        ColdRuntime::Scene3d(scene) => {
            for _ in 0..n {
                scene
                    .session
                    .advance(&mut scene.runtime, 0.016)
                    .map_err(PlayerError::Runtime)?;
                scene
                    .runtime
                    .frame(None, &Default::default())
                    .map_err(|e| PlayerError::Runtime(e.to_string()))?;
            }
            let (_digest, png, _w, _h) = scene
                .runtime
                .capture(scene.session.surface(), "smoke")
                .ok_or_else(|| {
                    PlayerError::Runtime("Scene3d smoke capture returned no frame".into())
                })?;
            let img = image::load_from_memory(&png)
                .map_err(|e| PlayerError::Runtime(format!("decode Scene3d PNG: {e}")))?
                .to_rgba8();
            events_dispatched.push("advance".into());
            (
                vec![format!("Scene3d {backend:?} rendered {n} GPU frames")],
                None,
                png,
                img.into_raw(),
            )
        }
        ColdRuntime::Widget(widget) => {
            let gpu = GpuDevice::new()
                .map_err(|e| PlayerError::Runtime(format!("GPU init failed: {e}")))?;
            let logical = Size::new(width.max(320) as f32, height.max(240) as f32);
            let mut surface = IcedSurface::new_borrowed(&gpu, logical, 1.0);
            let target = OffscreenTarget::new_sampled(&gpu, width.max(320), height.max(240))
                .map_err(|e| PlayerError::Runtime(format!("offscreen target failed: {e}")))?;

            let mut ui = PlayerIcedUi {
                product_name: product_name.clone(),
                backend,
                is_topdown: false,
                texts: widget.read_texts()?,
                handlers: widget.handlers(),
                rows: Vec::new(),
                tick_world: None,
                pending_dispatches: Vec::new(),
            };
            for idx in 0..n {
                if idx == 1 {
                    if let Some(first_handler) = ui.handlers.first().cloned() {
                        widget.dispatch(&first_handler)?;
                        events_dispatched.push(first_handler);
                        ui.texts = widget.read_texts()?;
                    }
                }
                surface.frame_into(&mut ui, &[], mouse::Cursor::Unavailable, &target);
            }
            let (png, rgba) = capture_png(&gpu, &target)
                .map_err(|e| PlayerError::Runtime(format!("capture PNG failed: {e}")))?;
            (ui.texts, None, png, rgba.into_raw())
        }
        ColdRuntime::Topdown(topdown) => {
            let gpu = GpuDevice::new()
                .map_err(|e| PlayerError::Runtime(format!("GPU init failed: {e}")))?;
            let logical = Size::new(width.max(320) as f32, height.max(240) as f32);
            let mut surface = IcedSurface::new_borrowed(&gpu, logical, 1.0);
            let target = OffscreenTarget::new_sampled(&gpu, width.max(320), height.max(240))
                .map_err(|e| PlayerError::Runtime(format!("offscreen target failed: {e}")))?;

            let mut ui = PlayerIcedUi {
                product_name: product_name.clone(),
                backend,
                is_topdown: true,
                texts: Vec::new(),
                handlers: Vec::new(),
                rows: topdown.rows().to_vec(),
                tick_world: topdown.scout_world(),
                pending_dispatches: Vec::new(),
            };
            for _ in 0..n {
                topdown.tick(1.0, 0.0, 0.016)?;
                events_dispatched.push("tick".into());
                ui.rows = topdown.rows().to_vec();
                ui.tick_world = topdown.scout_world();
                surface.frame_into(&mut ui, &[], mouse::Cursor::Unavailable, &target);
            }
            let (png, rgba) = capture_png(&gpu, &target)
                .map_err(|e| PlayerError::Runtime(format!("capture PNG failed: {e}")))?;
            (
                vec![format!("Topdown2D {backend:?} rendered {n} GPU frames")],
                ui.tick_world,
                png,
                rgba.into_raw(),
            )
        }
    };

    check_non_blank_png("smoke-png", &png_bytes)?;
    check_non_blank_rgba("smoke-rgba", &rgba_raw)?;

    if let Some(parent) = smoke_out.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(smoke_out, &png_bytes)?;

    runtime.close();

    Ok(PlayerSmokeReport {
        format: "forge.player-report/1".into(),
        product_name,
        backend,
        shape,
        uses_av_fallback: false,
        asset_licenses,
        texts,
        events_dispatched,
        tick_world,
        passed: true,
    })
}

pub fn run_windowed(
    product_name: String,
    backend: OutputBackend,
    runtime: ColdRuntime,
    width: u32,
    height: u32,
) -> Result<(), PlayerError> {
    let event_loop = EventLoop::new()
        .map_err(|e| PlayerError::Runtime(format!("create winit event loop failed: {e}")))?;
    let mut app = WindowedPlayerApp::new(product_name, backend, runtime, width, height);
    event_loop
        .run_app(&mut app)
        .map_err(|e| PlayerError::Runtime(format!("window event loop error: {e}")))?;
    Ok(())
}

enum WindowGfx {
    Iced {
        gpu: Box<GpuDevice>,
        surface: Box<IcedSurface>,
        offscreen: Box<OffscreenTarget>,
        target: Box<WindowTarget>,
        blit: FullScreenBlit,
        ui: Box<PlayerIcedUi>,
    },
    Scene3d {
        target: Box<WindowTarget>,
        blit: FullScreenBlit,
    },
}

struct WindowedPlayerApp {
    product_name: String,
    backend: OutputBackend,
    runtime: Option<ColdRuntime>,
    width: u32,
    height: u32,
    window: Option<Arc<Window>>,
    gfx: Option<WindowGfx>,
    cursor: [f32; 2],
    pending_events: Vec<Event>,
}

impl WindowedPlayerApp {
    fn new(
        product_name: String,
        backend: OutputBackend,
        runtime: ColdRuntime,
        width: u32,
        height: u32,
    ) -> Self {
        Self {
            product_name,
            backend,
            runtime: Some(runtime),
            width: width.max(320),
            height: height.max(240),
            window: None,
            gfx: None,
            cursor: [0.0, 0.0],
            pending_events: Vec::new(),
        }
    }
}

impl ApplicationHandler for WindowedPlayerApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.product_name.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(
                self.width as f64,
                self.height as f64,
            ));
        let Ok(win) = event_loop.create_window(attrs).map(Arc::new) else {
            event_loop.exit();
            return;
        };
        let size = win.inner_size();
        let scale = win.scale_factor() as f32;
        let pw = size.width.max(1);
        let ph = size.height.max(1);

        let Some(rt) = self.runtime.as_mut() else {
            event_loop.exit();
            return;
        };

        let gfx = match rt {
            ColdRuntime::Scene3d(scene) => {
                let Ok(target) = WindowTarget::new(scene.runtime.gpu(), win.clone(), pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let _ = scene
                    .runtime
                    .resize_surface(scene.session.surface(), [pw as f32, ph as f32]);
                let blit = FullScreenBlit::new(scene.runtime.gpu().device(), target.format());
                WindowGfx::Scene3d {
                    target: Box::new(target),
                    blit,
                }
            }
            ColdRuntime::Widget(widget) => {
                let Ok(gpu) = GpuDevice::new() else {
                    event_loop.exit();
                    return;
                };
                let Ok(target) = WindowTarget::new(&gpu, win.clone(), pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let Ok(offscreen) = OffscreenTarget::new_sampled(&gpu, pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let logical = Size::new(pw as f32 / scale, ph as f32 / scale);
                let surface = IcedSurface::new_borrowed(&gpu, logical, scale);
                let blit = FullScreenBlit::new(gpu.device(), target.format());
                let ui = PlayerIcedUi {
                    product_name: self.product_name.clone(),
                    backend: self.backend,
                    is_topdown: false,
                    texts: widget.read_texts().unwrap_or_default(),
                    handlers: widget.handlers(),
                    rows: Vec::new(),
                    tick_world: None,
                    pending_dispatches: Vec::new(),
                };
                WindowGfx::Iced {
                    gpu: Box::new(gpu),
                    surface: Box::new(surface),
                    offscreen: Box::new(offscreen),
                    target: Box::new(target),
                    blit,
                    ui: Box::new(ui),
                }
            }
            ColdRuntime::Topdown(topdown) => {
                let Ok(gpu) = GpuDevice::new() else {
                    event_loop.exit();
                    return;
                };
                let Ok(target) = WindowTarget::new(&gpu, win.clone(), pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let Ok(offscreen) = OffscreenTarget::new_sampled(&gpu, pw, ph) else {
                    event_loop.exit();
                    return;
                };
                let logical = Size::new(pw as f32 / scale, ph as f32 / scale);
                let surface = IcedSurface::new_borrowed(&gpu, logical, scale);
                let blit = FullScreenBlit::new(gpu.device(), target.format());
                let ui = PlayerIcedUi {
                    product_name: self.product_name.clone(),
                    backend: self.backend,
                    is_topdown: true,
                    texts: Vec::new(),
                    handlers: Vec::new(),
                    rows: topdown.rows().to_vec(),
                    tick_world: topdown.scout_world(),
                    pending_dispatches: Vec::new(),
                };
                WindowGfx::Iced {
                    gpu: Box::new(gpu),
                    surface: Box::new(surface),
                    offscreen: Box::new(offscreen),
                    target: Box::new(target),
                    blit,
                    ui: Box::new(ui),
                }
            }
        };

        let _ = SCENE3D_DEFAULT_PIXELS;
        let _ = SCENE3D_DEFAULT_EYE;
        self.window = Some(win);
        self.gfx = Some(gfx);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if let Some(rt) = self.runtime.take() {
                    rt.close();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                let w = size.width.max(1);
                let h = size.height.max(1);
                let scale = self
                    .window
                    .as_ref()
                    .map(|win| win.scale_factor() as f32)
                    .unwrap_or(1.0);
                if let (Some(gfx), Some(rt)) = (self.gfx.as_mut(), self.runtime.as_mut()) {
                    match (gfx, rt) {
                        (WindowGfx::Scene3d { target, .. }, ColdRuntime::Scene3d(scene)) => {
                            let _ = target.handle_resize(scene.runtime.gpu(), w, h);
                            let _ = scene
                                .runtime
                                .resize_surface(scene.session.surface(), [w as f32, h as f32]);
                        }
                        (
                            WindowGfx::Iced {
                                gpu,
                                surface,
                                offscreen,
                                target,
                                ..
                            },
                            _,
                        ) => {
                            let _ = target.handle_resize(gpu, w, h);
                            let _ = offscreen.resize(gpu, w, h);
                            let _ =
                                surface.resize(gpu, Size::new(w as f32 / scale, h as f32 / scale));
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let ev = match state {
                    ElementState::Pressed => {
                        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                    }
                    ElementState::Released => {
                        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                    }
                };
                self.pending_events.push(ev);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if matches!(event.logical_key, Key::Named(NamedKey::Escape)) {
                    if let Some(rt) = self.runtime.take() {
                        rt.close();
                    }
                    event_loop.exit();
                    return;
                }
                if let Some(ColdRuntime::Topdown(td)) = self.runtime.as_mut() {
                    let (ix, iy) = match &event.logical_key {
                        Key::Character(ch) => match ch.to_ascii_lowercase().as_str() {
                            "w" => (0.0, 1.0),
                            "s" => (0.0, -1.0),
                            "a" => (-1.0, 0.0),
                            "d" => (1.0, 0.0),
                            _ => (0.0, 0.0),
                        },
                        Key::Named(NamedKey::ArrowUp) => (0.0, 1.0),
                        Key::Named(NamedKey::ArrowDown) => (0.0, -1.0),
                        Key::Named(NamedKey::ArrowLeft) => (-1.0, 0.0),
                        Key::Named(NamedKey::ArrowRight) => (1.0, 0.0),
                        _ => (0.0, 0.0),
                    };
                    if ix != 0.0 || iy != 0.0 {
                        let _ = td.tick(ix, iy, 0.016);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(gfx), Some(rt), Some(win)) = (
                    self.gfx.as_mut(),
                    self.runtime.as_mut(),
                    self.window.as_ref(),
                ) else {
                    return;
                };
                let scale = win.scale_factor() as f32;
                let logical_cursor = mouse::Cursor::Available(Point::new(
                    self.cursor[0] / scale,
                    self.cursor[1] / scale,
                ));
                let events = std::mem::take(&mut self.pending_events);

                match (gfx, rt) {
                    (WindowGfx::Scene3d { target, blit }, ColdRuntime::Scene3d(scene)) => {
                        let _ = scene.session.advance(&mut scene.runtime, 0.016);
                        let _ = scene.runtime.frame(None, &Default::default());
                        if let Some(off) = scene.runtime.target(scene.session.surface()) {
                            let gpu = scene.runtime.gpu();
                            let _ = target.present_frame(gpu, |view| {
                                let mut encoder = gpu.device().create_command_encoder(
                                    &wgpu::CommandEncoderDescriptor {
                                        label: Some("forge-player 3d blit"),
                                    },
                                );
                                blit.blit(gpu.device(), &mut encoder, view, off.view());
                                gpu.queue().submit([encoder.finish()]);
                            });
                        }
                    }
                    (
                        WindowGfx::Iced {
                            gpu,
                            surface,
                            offscreen,
                            target,
                            blit,
                            ui,
                        },
                        ColdRuntime::Widget(widget),
                    ) => {
                        surface.frame_into(ui.as_mut(), &events, logical_cursor, offscreen);
                        for msg in ui.pending_dispatches.drain(..) {
                            let _ = widget.dispatch(&msg);
                        }
                        ui.texts = widget.read_texts().unwrap_or_default();
                        let _ = target.present_frame(gpu, |view| {
                            let mut encoder = gpu.device().create_command_encoder(
                                &wgpu::CommandEncoderDescriptor {
                                    label: Some("forge-player widget blit"),
                                },
                            );
                            blit.blit(gpu.device(), &mut encoder, view, offscreen.view());
                            gpu.queue().submit([encoder.finish()]);
                        });
                    }
                    (
                        WindowGfx::Iced {
                            gpu,
                            surface,
                            offscreen,
                            target,
                            blit,
                            ui,
                        },
                        ColdRuntime::Topdown(topdown),
                    ) => {
                        ui.rows = topdown.rows().to_vec();
                        ui.tick_world = topdown.scout_world();
                        surface.frame_into(ui.as_mut(), &events, logical_cursor, offscreen);
                        let _ = target.present_frame(gpu, |view| {
                            let mut encoder = gpu.device().create_command_encoder(
                                &wgpu::CommandEncoderDescriptor {
                                    label: Some("forge-player 2d blit"),
                                },
                            );
                            blit.blit(gpu.device(), &mut encoder, view, offscreen.view());
                            gpu.queue().submit([encoder.finish()]);
                        });
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(16),
        ));
    }
}
