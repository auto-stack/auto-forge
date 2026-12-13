# Creator Power Panels & Native File Dialogs

> Spec ID: `SD-POWERPANELS-01` (established by `PLAN-023`)

## 1. Multi-line `.at` Source Editor (`Workbench -> Files`)
- Selecting any non-`.forge/` `.at` file loads its full source buffer into `WorkbenchUiState` and renders an editable multi-line `iced::widget::text_editor` (`source-editor-input`) with `Save Source` (`source-save-btn`) and `Revert` (`source-revert-btn`).
- Before writing to disk or swapping the live product, `save_source_editor` runs `SourceIndex::build` and `LanguagePort::verify_project` on an in-memory candidate map. Syntax or semantic errors block commit, preserve both disk source and the live running product, populate `Workbench -> Diagnostics` with 1-based `(line, col)` diagnostics, and retain the unsaved editor buffer for repair.
- Clean saves commit through `ForgeAppSession::apply_changeset_live` (or `apply_changeset` + `restart_live_session_public` for 2D/3D), updating the live product while preserving `Ctrl+Z` / `Undo` rollback fidelity.

## 2. Clickable Diagnostics Panel (`Workbench -> Diag`)
- Lists structured parse/check diagnostics (`rel_path:line:col [code] message`).
- Clicking any diagnostic (`diag-item-{idx}`) opens `Workbench -> Files`, selects the offending file, preserves unsaved edits if the same file is already dirty, and focuses `editor_focus_line` on the failing line.

## 3. Scene Hierarchy Tree (`Workbench -> Tree`)
- Extracts scene nodes across UI widgets, 2D scenes, and 3D `view-3d` lights/primitives/instanced meshes from `SourceIndex` (`SceneInstance`) and verified runtime structures.
- Selecting `hierarchy-node-{idx}` synchronizes `session.selection`, `session.inspector`, `Canvas2dProgram::selected_instance`, and 3D `View3dGpuSession` highlighting even for occluded elements.

## 4. Bottom AI Bar Explicit Scope Selector & Memory Manager (`Workbench -> Mem`)
- The bottom AI bar exposes `ai-scope-single`, `ai-scope-collection`, and `ai-scope-rule` selector chips (`ScopeTier`). Selecting `Collection` or `Rule` routes prompt submission through `ScopeCoordinator` (`studio-scope-modal`), blocking AI provider dispatch until explicit human confirmation (`scope-confirm-btn` / `scope-fallback-single-btn` / `scope-cancel-btn`).
- `Workbench -> Mem` exposes `ProjectMemoryStore` (`.forge/memory.json`) listing, secret-redacted addition, in-place editing, and deletion while guaranteeing `.forge/` never appears in `Workbench -> Files` or exported packages.

## 5. Native OS File / Folder Dialogs (`FileDialogPort`)
- `crates/forge-studio/src/file_dialog.rs` defines `FileDialogPort` (`pick_open_file`, `pick_folder`) with Windows STA WinForms `NativeFileDialog` and deterministic test injection (`set_file_dialog_port`) wired to Launcher (`launcher-browse-btn`), Assets (`asset-browse-btn`), and Export Modal (`export-browse-btn`).
