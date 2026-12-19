# Desktop Studio Shell (`SD-STUDIO-01`)

> PLAN-047 更新。窗口重绘、工作台缓存、模块位置和计时持久化以[增量渲染与计时规范](incremental-render-and-modules.md)为准。

Status: implemented & verified in [PLAN-010](../plans/archive/010-desktop-studio-executable-and-gpu-composition.md).

## 1. Binary & Workspace Layout

`crates/forge-studio` produces `auto-forge.exe` (`[[bin]] name = "auto-forge"`), layered over `ForgeAppSession` and `agp`:

- `cli.rs`: parses `--project <dir>`, `--smoke-frames <N>`, `--smoke-out <png>`, `--report <json>`, `--script <json>`, `--width <u32>`, `--height <u32>`. Invalid/nonexistent project paths fail closed before launching GPU/window loops and never mutate unrelated workspace files.
- `studio_app.rs`:
  - `ProductSurfaceUi`: `agp::host::iced_surface::SurfaceUi` presenting the live `ForgeAppSession` / `Observation` state (theme accent derived from model fields, live text nodes, primary interaction trigger, Edit selection highlight).
  - `StudioOverlayUi`: transparent (`Color::TRANSPARENT`) overlay HUD exposing mode switches (`Create` / `Edit` / `Play` / `Pick`), `Accept`, `Export AC`, `Export A2R`, reset confirmation buttons, and live inspector readouts.
  - `StudioRuntime`: enforces single-receiver routing (`overlay_surface` widget bounds checked first when `!Play`; `Create` dispatches product actions; `Edit` selects `SourceKey` without firing product actions; `Play` hides the creation overlay and rejects source edits until `HostEscape` / `ModeCreate`).
- `compositor.rs`: owns one shared `GpuDevice::new()` (no silent software fallback), two sampled `IcedSurface` textures, a sampled composite `OffscreenTarget`, and `PortalQuadPipeline` (premultiplied-over blending). Windowed mode presents via `WindowTarget` + `FullScreenBlit`; headless smoke mode executes `capture_png` + `sha256_hex` and writes `SmokeReport`.
