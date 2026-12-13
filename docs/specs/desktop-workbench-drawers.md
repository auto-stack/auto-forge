# Desktop Workbench Drawers (`SD-WBDRAWER-01`)

> Implements [PLAN-018](../plans/archive/018-multifile-explorer-and-asset-workbench-ui.md). Exposes multi-file exploration, cross-file atomic symbol renaming, and managed asset import/hot-swap/undo inside `auto-forge.exe`'s collapsible left Workbench drawer (`crates/forge-studio/src/workbench.rs`, `studio_app.rs`, `compositor.rs`).

## 1. Collapsible Left Workbench Drawer (`studio-workbench`)

- **Toolbar Toggle (`workbench-toggle`)**: Collapses or expands the left `studio-workbench` drawer (`Files` / `Assets` tabs) in `Create` / `Edit` modes.
- **Play-Mode Isolation**: When `mode == InteractionMode::Play`, `StudioRuntime::overlay_drawn()` is `false`; the workbench drawer is not rendered, excluded from `overlay_occluder_rects`, and cannot intercept product mouse or keyboard input until `Escape` exits Play mode.

## 2. `Files & Refactor` Tab (`workbench-tab-files`)

- Lists project source files (`pac.at` and `src/*.at`) in deterministic lexical order, strictly excluding `.forge/` metadata files (`memory.json`, telemetry, settings).
- Selecting a file loads its module symbols (via `forge_project::build_multifile_reference_graph`) and a read-only source snippet preview (`WorkbenchUiState::selected_file_preview`).
- Filling `rename-target-input` (`new_name`) and clicking `Preview Rename` (`rename-preview-btn`) calls `forge_project::plan_cross_file_rename`, rendering affected file paths and reference counts without mutating disk state.
- Clicking `Apply Rename` (`rename-apply-btn`) commits the multi-file `Changeset` cleanly and refreshes the active runtime; `Undo` (`action-undo` / `Ctrl+Z`) rolls back the grouped cross-file rename atomically.

## 3. `Assets` Tab (`workbench-tab-assets`)

- Lists all licensed assets currently registered in `project.asset_files` alongside truncated SHA-256 digests and license labels.
- Import controls (`asset-source-input`, `asset-kind-{png,mesh,ogg,wav}`, `asset-rel-input`, `asset-license-input`, `asset-import-btn`) validate and import external assets via `AssetWorkbench::import_asset`, synchronously advancing `AssetGenerationManager::complete_replacement` frame-pin generations (`tracked_generations`) on live activation.
- `Undo Last Asset` (`asset-undo-btn`) invokes `AssetWorkbench::undo_last_asset`, restoring previous bytes/removal on disk and advancing the tracked generation.
- Validation failures (bad PNG/Mesh/Audio magic or JSON structure, empty license, path traversal `..`) render inline in `workbench.asset_error` without modifying `project.asset_files`, disk files, or active generation counters.
