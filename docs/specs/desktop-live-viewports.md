# Desktop Live Viewports (`SD-VIEWPORT-01`)

> Implements [PLAN-017](../plans/archive/017-live-2d-canvas-and-interactive-3d-viewport.md). Defines live `Scene2D` canvas rendering/picking and interactive `View3dGpuSession` spherical orbit/pan/zoom camera controls & selection highlight across `forge-runtime` and `forge-studio`.

## 1. Live 2D Canvas (`crates/forge-studio/src/canvas2d.rs`)

- When `ProjectProfileKind::Scene2D` is active, `ProductSurfaceUi` renders an `iced::widget::canvas::Canvas` backed by `Canvas2dProgram` full-bleed across the workspace viewport.
- `fit_2d_viewport` auto-fits meter/tile-scaled scenes (`max_span < 60.0`) onto the window dimensions while preserving `zoom = 1.0` for pixel-space 2D scenes.
- `world_to_canvas` is the exact inverse of `ViewportTransform::screen_to_world_2d` so visual shapes and `ForgeAppSession::click_at` picking remain strictly aligned across resize and pan.
- Selected `Scene2D` instances receive a gold selection rectangle outline in `Create`/`Edit` modes; `Play` mode routes WASD/Arrow keys into `TopdownAvSession::tick` (or `PreviewSession::dispatch_event`) and redraws updated actor positions live.

## 2. Interactive 3D Viewport (`crates/forge-runtime/src/view3d_gpu.rs`, `compositor.rs`)

- `View3dGpuSession` exposes spherical camera controls (`orbit_camera` with `pitch` clamped to `[-1.45, 1.45]`, `pan_camera` in view-aligned right/up screen space, `zoom_camera` with distance clamped to `[0.8, 120.0]`) synchronized with `LightingEnvFrame::camera_vp` and `eye_pos`.
- `render_gpu_frame()` freezes the exact rendered `Camera3d`, surface dimensions, and instance transforms into `FrozenView3dFrame` so `pick_at_logical_point` (`raycast`) operates on the identical frame shown on screen after any orbit, pan, zoom, or resize.
- `set_highlighted_instance(Option<&str>)` updates `LightingEnvFrame::batches` tint/emissive visual feedback without altering pick geometry.
- `StudioCompositor` routes right-drag orbit, middle-drag pan, mouse-wheel zoom, `Pick3d` with UI overlay occluder rect checks, and resize updates (`OffscreenTarget`, `IcedSurface`, `Camera3d` aspect, and `ViewportTransform`) uniformly across windowed and headless smoke execution.
