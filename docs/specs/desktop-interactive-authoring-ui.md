# Desktop Interactive Authoring UI (`SD-AUTHUI-01`)

> Implements [PLAN-016](../plans/archive/016-interactive-ai-bar-editable-inspector-and-scope-dialogs.md). Extends the desktop authoring HUD of `auto-forge.exe` (`crates/forge-studio/src/authoring.rs`, `studio_app.rs`, `compositor.rs`) and live state continuity in `forge-runtime`/`forge-app`.

## 1. Authoring Surface Regions (`Create` / `Edit` Modes)

1. **Top Toolbar (`studio-toolbar`)**:
   - Retains `return-home`, `mode-create`, `mode-edit`, `mode-play`, `mode-pick`, `accept-preview`, `export-ac`, `export-a2r`.
   - Adds `action-undo` (`Undo`) and `action-redo` (`Redo`), backed by `ForgeAppSession::{undo_live, redo_live}` (or `undo`/`redo` when `live_edit` is inactive).
2. **Right Inspector Drawer (`studio-inspector`)**:
   - Displays each editable `InspectorProperty` as a paired `text_input` (`inspector-input-{idx}`) and `Apply` (`inspector-apply-{idx}`) submitting `EditIntent` through `prepare_and_preview` + `accept_preview_live`, keeping selection synced across revisions.
   - Surfacing incompatible schema reset confirmations (`confirm-reset`, `cancel-reset`) and progressive `CreationSlotCard`s (`slot-trigger-{idx}`, `slot-recommend-{idx}`, `slot-defer-{idx}`, `slot-accept-{idx}`) powered by `ProgressiveCoordinator` + `ProjectMemoryStore`.
3. **Bottom AI Prompt & Diff Preview Bar (`studio-ai-bar`)**:
   - `ai-prompt-input`, `ai-ask-btn`, `ai-cancel-btn`.
   - When a job reaches `JobState::PreviewReady`, renders proposal explanation, affected files, and per-file `-` / `+` diff lines alongside `ai-accept-btn` (live swap via `ForgeAppSession::accept_agent_job_live`) and `ai-reject-btn` (`AgentOrchestrator::reject_job`, leaving the project untouched).
4. **Three-Tier Scope Confirmation Modal (`studio-scope-modal`)**:
   - Invokes `ScopeCoordinator::{preview_collection, preview_generator_rule}` before calling any `AgentPort` for `ExplicitCollection` or `GeneratorRule` scopes.
   - Displays impact description, affected files, and rule summary with `scope-confirm-btn`, `scope-fallback-single-btn`, and `scope-cancel-btn`.

## 2. Live-State Preservation & `Play` Mode Isolation

- Studio live editing preserves allowlisted runtime state (`count`, `score`, and `PreservationAllowlist::default_app_and_game()`) across compatible Inspector edits, AI acceptances, `Undo`, and `Redo` without clobbering edited config parameters (`step`).
- When `mode == InteractionMode::Play`, `StudioRuntime::overlay_drawn()` is `false`: all authoring bars, drawers, and modals are hidden, overlay actions/inputs are rejected, keyboard shortcuts (`Ctrl+Z`/`Ctrl+Y`) are suspended for Studio and forwarded (alongside movement/action keys) exclusively to the running product until `Escape` returns to `Create`.
