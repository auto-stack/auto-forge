# Windowed Pointer Routing (`SD-WINROUTE-01`)

> Implements [PLAN-020](../plans/archive/020-windowed-pointer-routing-and-toolbar-cleanup.md). Defines single-receiver left-pointer routing, viewport picking in `Edit` / `Alt+Click`, and unified toolbar export modal opening in `forge-studio`.

> PLAN-044/045 update. [Selection and input](component-picking-and-input.md) and [contextual tools](product-only-context-toolkit.md) supersede the historical routing below. Hidden tools in Create still allow component selection.

## 1. Single-Receiver Window Pointer Routing (`crates/forge-studio/src/compositor.rs`)

- `StudioCompositor::route_window_left_click(&mut self, &mut StudioRuntime, logical_pt, alt_held) -> WindowClickOutcome` guarantees strictly one receiver per press:
  1. When `!runtime.overlay_drawn()` (`Play` mode), left clicks route exclusively to `ProductSurface` (UI clicks or `Scene2D` coordinates).
  2. When `point_hits_overlay` matches any rect in `StudioOverlayUi::overlay_occluder_rects()` (toolbar, workbench drawer, inspector, bottom AI bar, scope confirmation modal, or export modal), clicks route exclusively to `StudioOverlay` and never fall through to the product surface or 2D/3D viewport pickers.
  3. On unoccluded viewport areas:
     - `Edit` mode or `Create + Alt`: performs 3D raycast picking (`View3d` via `View3dGpuSession::pick_at_logical_point` + highlight sync + inspector selection), 2D canvas picking (`Scene2D` via `ForgeAppSession::pick_2d_canvas_at`), or UI element picking (`UiWidget` by visible component bounds, clearing selection on a miss). Clicking empty 3D sky or empty 2D space clears selection (`None`) and removes 3D highlight.
     - Plain `Create` mode: forwards left clicks directly to `ProductSurface` while resetting pending studio events.
- `WindowedStudioApp` tracks press-to-release ownership via `ActivePointerTarget::{ProductSurface, StudioOverlay, ViewportPick}`, forwards cursor moves only to the active target (or hovered unoccluded/occluded surface when idle), and clears pointer/drag capture on `Focused(false)`, mode transitions, or `Escape`.

## 2. Unified Export Toolbar Controls (`crates/forge-studio/src/studio_app.rs`)

- Clicking `export-ac` or `export-a2r` on the top toolbar opens `studio-export-modal` preselected to `OutputBackend::Ac` or `OutputBackend::A2r`, executes `refresh_gate()` immediately, and preserves status feedback without creating duplicate export state machines.
