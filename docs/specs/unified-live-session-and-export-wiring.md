# Unified Live Session & Export Wiring (`SD-UNIFY-01`)

Status: implemented & verified in [PLAN-009](../plans/archive/009-unified-live-session-and-cross-crate-wiring.md).

## 1. Crate Dependency Topology

`forge-app -> { forge-project, forge-runtime, forge-agent, forge-outputs }`

No cyclic workspace dependencies exist (`forge-outputs` depends only on `forge-project` and `forge-runtime`).

## 2. Unified `ForgeAppSession` Coordination (`crates/forge-app/src/session.rs`)

- **Authority & Lifecycle**: `ForgeAppSession` owns `PreviewSession` (`self.live`), optional `LiveEditSession` (`self.live_edit`), optional `World3dSession` (`self.world3d`), shared `OwnerRegistry` (`self.registry`), and `pending_reset: Option<PendingResetInfo>`. Calling `close()` (or dropping `ForgeAppSession`) releases `live_edit`, `world3d`, and `live` deterministically so `OwnerRegistry::active_count()` and `World3dOwnerTracker::active_count()` return to zero.
- **Live Editing & Reset Confirmation**:
  - `enable_live_editing(allowlist)` attaches `LiveEditSession` bound to the active project root and shared `OwnerRegistry`.
  - `accept_preview_live(fault)` stages the candidate revision through `LiveEditSession::accept_preserving_live_state(...)`:
    - Compatible changes preserve live state (e.g. `input_text`) without restarting the running session, then resync `PreviewSession` without losing live fields.
    - Incompatible schema changes preserve the existing interactive live session and return `LiveAcceptOutcome::NeedsResetConfirmation { pending }` rather than restarting silently.
  - `confirm_incompatible_reset(fault)` executes explicit Stop/Run only after confirmation; `cancel_incompatible_reset()` clears the pending confirmation and discards the queued candidate cleanly.
  - `undo_live()` rolls back project history via `ForgeProject::undo_last()` and reapplies via `LiveEditSession::undo_preserving_live_state(...)`.
- **3D Viewport Linkage**:
  - `attach_world3d(tracker)` mounts a `World3dSession` tied to the current project.
  - `pick_world3d(x, y, width, height)` honors `InteractionMode`: `Play` mode rejects edit picking cleanly, whereas `Create`/`Edit` delegate raycasting to `World3dSession` and return mapped `SourceKey`s.
- **Gated Product Export**:
  - `export_product(backend, out_dir, ac_text_lib, grants)` runs `CreationGate::can_export()` first (blocking with `UnboundCreationSlot` diagnostics on unbound slots without touching `last-good` outputs), exports an isolated `forge.source-package/1`, and invokes `build_ac_output` or `build_a2r_output`.

## 3. Studio Shell Wiring (`apps/forge/src/front/app.at`)

`apps/forge/src/front/app.at` exposes:
- Messages: `ConfirmReset`, `CancelReset`, `ExportAc`, `ExportA2r`
- Model state: `active_scene_kind` (`"widget" | "scene2d" | "world3d"`), `needs_reset_confirm`, `reset_scope_text`, `export_status`
