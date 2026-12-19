# Interactive 2D/3D Transform Gizmos & Enhanced Source Editor

> Spec ID: `SD-GIZMOED-01` (established by `PLAN-024`)

## 1. 2D Canvas Transform Gizmo (`forge-studio::canvas2d`)
- Visible and hit-testable strictly when `InteractionMode::Edit` is active and a 2D instance (`selected_instance`) is selected; hidden in `Play` and `Create` modes.
- Renders orthogonal X (red), Y (green), and center move handles (`GizmoAxis::X | Y | Both`) anchored on the selected instance's rendered screen position (`gizmo_2d_handle_point`, `hit_test_gizmo_2d`).
- Dragging updates only an in-memory visual preview offset (`Canvas2dProgram::gizmo_preview_pos` / `apply_gizmo_2d_drag`) with zero disk writes or undo-history pollution until mouse release; releasing with non-zero displacement commits `EditKind::SetTuple2` transactionally via `Changeset` and supports full `Undo` rollback.

## 2. 3D GPU Transform Gizmo (`forge-runtime::view3d_gpu`)
- Visible and hit-testable strictly when `InteractionMode::Edit` (`set_gizmo_enabled(true)`) is active and a 3D instance is highlighted in `View3dGpuSession`; hidden in `Play` and `Create` modes.
- `View3dGpuSession` uploads a unit cylinder gizmo axis mesh and renders X (red), Y (green), and Z (blue) 3D arrows anchored at the selected instance's `world_center` (`gizmo_axis_screen_point`, `hit_test_gizmo_3d`).
- Dragging projects cursor delta onto the active world axis (`project_gizmo_drag_3d`) and updates `set_instance_preview_offset` live on the GPU without touching disk; releasing commits `EditKind::SetTuple3` (`forge-project::source_map`) while preserving reactive `.field` expressions on untouched axes and supporting full `Undo` rollback.

## 3. Auto `.at` Syntax Highlighting & Line/Diagnostic Gutter (`forge-studio::editor_highlight`)
- Zero-dependency `AtSyntaxHighlighter` implements `iced_wgpu::core::text::highlighter::Highlighter` (`tokenize_at_line`, `at_highlight_format`) distinguishing keywords (`node`, `widget`, `model`, `msg`, `on`, `view-2d`, `view-3d`, etc.), 2D/3D primitives, strings/backtick templates, numbers, `.field` members, and `//` comments.
- The left gutter (`source-line-gutter`) follows the editor viewport. Each visible logical line gets one number at its first visual row. Wrapped continuations leave the gutter blank. Diagnostic markers (`!`) take precedence over jump markers (`>`).
- Jumping to a diagnostic scrolls its line into view and keeps unsaved changes in the same file. A dirty draft must be saved or reverted before jumping to a different file.

## 4. One-Click Ask AI to Fix Diagnostics (`AskAiFixDiagnostics`)
- Clicking `diag-ai-fix-btn` (or `diag-ai-fix-files-btn`) packages the structured diagnostics (`file`, `line`, `col`, `code`, `message`) together with the active source buffer into a targeted repair prompt via `submit_ai_request` (`AgentPort::propose`), surfacing a reviewable `PendingAiProposal` (`Accept AI` / `Reject AI`).
