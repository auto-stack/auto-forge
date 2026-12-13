//! GPU compositor owning `GpuDevice`, `IcedSurface`s, `PortalQuadPipeline`, `FullScreenBlit`,
//! and headless / windowed runners for `auto-forge.exe`.

use crate::cli::StudioCliArgs;
use crate::script::{SmokeReport, StudioAdapterReport, StudioScriptAction};
use crate::studio_app::{StudioModeLabel, StudioRuntime};
use agp::host::iced_surface::IcedSurface;
use agp::renderer::capture::{capture_png, sha256_hex};
use agp::renderer::composition::{FullScreenBlit, PortalQuadPipeline};
use agp::renderer::error::RendererError;
use agp::renderer::{GpuDevice, OffscreenTarget, WindowTarget};
use forge_app::{ForgeAppError, InteractionMode};
use forge_runtime::view3d_gpu::{View3dGpuError, View3dGpuSession};
use forge_runtime::ProjectProfileKind;
use iced_wgpu::core::{mouse, Event, Size};
use iced_wgpu::wgpu;
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

#[derive(Debug, Error)]
pub enum StudioError {
    #[error("forge-app error: {0}")]
    App(#[from] ForgeAppError),

    #[error("GPU renderer error: {0}")]
    Renderer(#[from] RendererError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("desktop window event loop error: {0}")]
    EventLoop(String),

    #[error("view3d GPU error: {0}")]
    View3d(#[from] View3dGpuError),
}

/// Real `wgpu` offscreen compositor used both headless (`--smoke-frames`) and by the live window.
pub struct StudioCompositor {
    pub gpu: Arc<GpuDevice>,
    pub product_surface: IcedSurface,
    pub studio_surface: IcedSurface,
    pub composite_target: OffscreenTarget,
    pub portal_quad: PortalQuadPipeline,
    pub view3d: Option<View3dGpuSession>,
    pub view3d_revision: u64,
    pub width: u32,
    pub height: u32,
    pub frames_rendered: u64,
}

impl StudioCompositor {
    pub fn new(width: u32, height: u32, scale: f32) -> Result<Self, StudioError> {
        let gpu = Arc::new(GpuDevice::new()?);
        let logical = Size::new(width as f32 / scale, height as f32 / scale);
        let product_surface = IcedSurface::new(&gpu, logical, scale)?;
        let studio_surface = IcedSurface::new(&gpu, logical, scale)?;
        let composite_target = OffscreenTarget::new_sampled(&gpu, width, height)?;
        let portal_quad = PortalQuadPipeline::new(gpu.device(), OffscreenTarget::FORMAT);
        Ok(Self {
            gpu,
            product_surface,
            studio_surface,
            composite_target,
            portal_quad,
            view3d: None,
            view3d_revision: 0,
            width,
            height,
            frames_rendered: 0,
        })
    }

    pub fn sync_view3d(&mut self, runtime: &StudioRuntime) -> Result<(), StudioError> {
        if runtime.session.live.profile != ProjectProfileKind::View3d {
            return Ok(());
        }
        let rev = runtime.session.project.revision.seq;
        match self.view3d.as_mut() {
            None => {
                let v3d = View3dGpuSession::open_project_with_gpu(
                    Arc::clone(&self.gpu),
                    &runtime.session.project.source_files,
                    Some(&runtime.session.project.source_index),
                    rev,
                    self.width,
                    self.height,
                    None,
                )?;
                self.view3d = Some(v3d);
                self.view3d_revision = rev;
            }
            Some(v3d) if rev != self.view3d_revision => {
                v3d.reload_project(
                    &runtime.session.project.source_files,
                    Some(&runtime.session.project.source_index),
                    rev,
                )?;
                self.view3d_revision = rev;
            }
            Some(_) => {}
        }
        Ok(())
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f32) -> Result<(), StudioError> {
        if width == 0 || height == 0 {
            return Ok(());
        }
        let logical = Size::new(width as f32 / scale, height as f32 / scale);
        self.product_surface.resize(&self.gpu, logical)?;
        self.studio_surface.resize(&self.gpu, logical)?;
        self.composite_target.resize(&self.gpu, width, height)?;
        if let Some(v3d) = self.view3d.as_mut() {
            v3d.resize(width, height)?;
        }
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Render the product layer and optional Studio HUD layer, then composite onto `composite_target`.
    pub fn render_frame(
        &mut self,
        runtime: &mut StudioRuntime,
        product_events: &[Event],
        studio_events: &[Event],
        cursor: mouse::Cursor,
    ) {
        let _ = self.sync_view3d(runtime);
        let has_view3d = if let Some(v3d) = self.view3d.as_mut() {
            v3d.render_gpu_frame().is_ok()
        } else {
            false
        };
        if !has_view3d {
            let _ = self
                .product_surface
                .frame(&mut runtime.product_ui, product_events, cursor);
        }
        if runtime.overlay_drawn() {
            let _ = self
                .studio_surface
                .frame(&mut runtime.overlay_ui, studio_events, cursor);
        }

        let mut encoder =
            self.gpu
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("forge-studio composite"),
                });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("forge-studio composite pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.composite_target.view(),
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            let parent_size = [self.width as f32, self.height as f32];
            let rect = [0.0, 0.0, parent_size[0], parent_size[1]];
            let product_view = if has_view3d {
                self.view3d
                    .as_ref()
                    .expect("view3d checked")
                    .target_view()
                    .view()
            } else {
                self.product_surface.content()
            };
            self.portal_quad.draw(
                self.gpu.device(),
                self.gpu.queue(),
                &mut pass,
                product_view,
                rect,
                Some(rect),
                parent_size,
            );
            if runtime.overlay_drawn() {
                self.portal_quad.draw(
                    self.gpu.device(),
                    self.gpu.queue(),
                    &mut pass,
                    self.studio_surface.content(),
                    rect,
                    Some(rect),
                    parent_size,
                );
            }
        }
        self.gpu.queue().submit([encoder.finish()]);
        self.gpu.wait_idle();
        self.frames_rendered += 1;
    }

    /// Capture the current GPU composite texture into PNG bytes and verify non-uniformity.
    pub fn capture_png_and_stats(&self) -> Result<(Vec<u8>, String, usize), StudioError> {
        let (png_bytes, rgba) = capture_png(&self.gpu, &self.composite_target)?;
        let sha = sha256_hex(&png_bytes);
        let mut distinct = HashSet::new();
        let step_x = (rgba.width() / 64).max(1);
        let step_y = (rgba.height() / 64).max(1);
        for y in (0..rgba.height()).step_by(step_y as usize) {
            for x in (0..rgba.width()).step_by(step_x as usize) {
                let p = rgba.get_pixel(x, y).0;
                distinct.insert([p[0], p[1], p[2]]);
            }
        }
        Ok((png_bytes, sha, distinct.len()))
    }
}

/// Run headless real-GPU smoke frames and optional script replay, emitting PNG & JSON evidence.
pub fn run_headless_smoke(args: &StudioCliArgs) -> Result<SmokeReport, StudioError> {
    let mut runtime = StudioRuntime::open(&args.project, args.width, args.height)?;
    let mut compositor = StudioCompositor::new(args.width, args.height, 1.0)?;

    let target_frames = args.smoke_frames.unwrap_or(1).max(1);
    for _ in 0..target_frames {
        compositor.render_frame(&mut runtime, &[], &[], mouse::Cursor::Unavailable);
    }

    let mut action_traces = Vec::new();
    if let Some(script_path) = &args.script {
        let raw = fs::read_to_string(script_path)?;
        let actions: Vec<StudioScriptAction> = serde_json::from_str(&raw)?;
        for (idx, action) in actions.iter().enumerate() {
            let mut trace =
                runtime.execute_script_step(idx, action, &mut compositor.studio_surface)?;
            compositor.render_frame(&mut runtime, &[], &[], mouse::Cursor::Unavailable);
            if let StudioScriptAction::CapturePng { path } = action {
                let (png, sha, _) = compositor.capture_png_and_stats()?;
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(path, png)?;
                trace.png_sha256 = Some(sha);
            }
            action_traces.push(trace);
        }
    }

    let (png_bytes, png_sha, distinct_rgb_samples) = compositor.capture_png_and_stats()?;
    let composite_png_str = if let Some(out_path) = &args.smoke_out {
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(out_path, &png_bytes)?;
        Some(out_path.to_string_lossy().to_string())
    } else {
        None
    };

    let report = SmokeReport {
        adapter: StudioAdapterReport::from(compositor.gpu.adapter_info()),
        device_token: compositor.gpu.token().to_report(),
        frames_rendered: compositor.frames_rendered,
        composite_png: composite_png_str,
        composite_png_sha256: png_sha,
        distinct_rgb_samples,
        non_uniform_pixels: distinct_rgb_samples > 1,
        portal_upload_bytes: compositor.portal_quad.uploads.snapshot().bytes_rewritten,
        final_mode: StudioModeLabel::as_str(runtime.session.dispatcher.mode).to_string(),
        final_revision: format!("r{}", runtime.session.project.revision.seq),
        overlay_drawn_final: runtime.overlay_drawn(),
        selected_node: runtime.selected_node.clone(),
        actions: action_traces,
    };

    if let Some(report_path) = &args.report {
        write_report(report_path, &report)?;
    }

    runtime.session.close();
    Ok(report)
}

fn write_report(path: &Path, report: &SmokeReport) -> Result<(), StudioError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(report)?)?;
    Ok(())
}

/// Interactive desktop `winit` host for `auto-forge.exe`.
pub fn run_windowed_studio(args: &StudioCliArgs) -> Result<(), StudioError> {
    let runtime = StudioRuntime::open(&args.project, args.width, args.height)?;
    let mut app = WindowedStudioApp {
        width: args.width,
        height: args.height,
        runtime: Some(runtime),
        window: None,
        target: None,
        blit: None,
        compositor: None,
        cursor: [0.0, 0.0],
        pending_events: Vec::new(),
    };
    let event_loop = EventLoop::new().map_err(|e| StudioError::EventLoop(e.to_string()))?;
    event_loop
        .run_app(&mut app)
        .map_err(|e| StudioError::EventLoop(e.to_string()))?;
    if let Some(rt) = app.runtime.take() {
        rt.session.close();
    }
    Ok(())
}

struct WindowedStudioApp {
    width: u32,
    height: u32,
    runtime: Option<StudioRuntime>,
    window: Option<Arc<Window>>,
    target: Option<WindowTarget>,
    blit: Option<FullScreenBlit>,
    compositor: Option<StudioCompositor>,
    cursor: [f32; 2],
    pending_events: Vec<Event>,
}

impl ApplicationHandler for WindowedStudioApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let Ok(window) = event_loop.create_window(
            Window::default_attributes()
                .with_title("AutoForge Desktop Studio")
                .with_inner_size(winit::dpi::LogicalSize::new(self.width, self.height)),
        ) else {
            event_loop.exit();
            return;
        };
        let window = Arc::new(window);
        let scale = window.scale_factor() as f32;
        let size = window.inner_size();
        let w = size.width.max(1);
        let h = size.height.max(1);
        let Ok(compositor) = StudioCompositor::new(w, h, scale) else {
            event_loop.exit();
            return;
        };
        let Ok(target) = WindowTarget::new(&compositor.gpu, window.clone(), w, h) else {
            event_loop.exit();
            return;
        };
        let blit = FullScreenBlit::new(compositor.gpu.device(), target.format());
        self.window = Some(window);
        self.target = Some(target);
        self.blit = Some(blit);
        self.compositor = Some(compositor);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                if let Some(rt) = self.runtime.take() {
                    rt.session.close();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let (Some(comp), Some(target), Some(win)) = (
                    self.compositor.as_mut(),
                    self.target.as_mut(),
                    self.window.as_ref(),
                ) {
                    let scale = win.scale_factor() as f32;
                    let _ = target.handle_resize(&comp.gpu, size.width.max(1), size.height.max(1));
                    let _ = comp.resize(size.width.max(1), size.height.max(1), scale);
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
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    if let Some(rt) = self.runtime.as_mut() {
                        match &event.logical_key {
                            Key::Named(NamedKey::Escape) => {
                                if rt.session.dispatcher.mode == InteractionMode::Play {
                                    rt.session.set_mode(InteractionMode::Create);
                                    rt.sync_surfaces();
                                }
                            }
                            Key::Character(ch) if ch.as_str() == "1" => {
                                rt.session.set_mode(InteractionMode::Create);
                                rt.sync_surfaces();
                            }
                            Key::Character(ch) if ch.as_str() == "2" => {
                                rt.session.set_mode(InteractionMode::Edit);
                                rt.sync_surfaces();
                            }
                            Key::Character(ch) if ch.as_str() == "3" => {
                                rt.session.set_mode(InteractionMode::Play);
                                rt.sync_surfaces();
                            }
                            _ => {}
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let (Some(comp), Some(rt), Some(target), Some(blit), Some(win)) = (
                    self.compositor.as_mut(),
                    self.runtime.as_mut(),
                    self.target.as_mut(),
                    self.blit.as_ref(),
                    self.window.as_ref(),
                ) else {
                    return;
                };
                let scale = win.scale_factor() as f32;
                let logical_cursor = mouse::Cursor::Available(iced_wgpu::core::Point::new(
                    self.cursor[0] / scale,
                    self.cursor[1] / scale,
                ));
                let events = std::mem::take(&mut self.pending_events);
                if rt.overlay_drawn() {
                    comp.render_frame(rt, &[], &events, logical_cursor);
                } else {
                    comp.render_frame(rt, &events, &[], logical_cursor);
                }
                let _ = rt.apply_surface_messages();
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
