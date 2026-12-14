# Real-Machine E2E Visual Baseline & UX Polish

> Spec ID: `SD-REALE2E-01` (established by `PLAN-026`)

## 1. Real Binary End-to-End Verification (`auto-forge.exe` & `forge-player.exe`)
- `forge-studio` E2E verification builds and launches real `auto-forge.exe` (`--project <dir> --home <dir> --smoke-frames ...`) and `forge-player.exe` (`--smoke-frames ...`, `--verify`), covering Launcher, App (`ProductIcedUi` + syntax-highlighted `.at` Source Editor), 2D (`Canvas2dProgram` PNG sprites + X/Y Gizmo), 3D (`View3dGpuSession` PBR GLB + RGB 3D Gizmo), and exported cold-run standalone bundles.

## 2. Dark Theme Contrast, Non-Overlapping HUD Bounds & 3D Gizmo Legibility
- Studio and Launcher text inputs (`dark_input_style`), source editor (`dark_editor_style` inside `#0D121B` container), and HUD surfaces (`0.96` dark background on `studio-toolbar`, `studio-workbench`, `studio-inspector`) maintain readable foreground/background contrast.
- `ProductIcedUi` reserves `{ top: 56.0, right: 24.0, bottom: 56.0, left: 24.0 }` outer padding inside Studio so product content is not occluded beneath the top toolbar; `studio-toolbar`, `studio-workbench`, `studio-inspector`, and `studio-ai-bar` maintain non-zero, non-overlapping layout bounds.
- `View3dGpuSession` scales 3D Gizmo handles proportionally to camera distance (`(dist * 0.28).clamp(1.35, 3.8)`, radius `0.065`) and limits textured selection emissive tint to `[0.22, 0.16, 0.04]` so PBR textures remain legible while selected.

## 3. Global Shortcuts & AI Error Prompt Preservation
- `WindowedStudioApp` and `StudioCompositor::execute_workspace_script_step` handle `Ctrl+S` -> `SourceEditorSave`, `Ctrl+Z`/`Ctrl+Y` -> Undo/Redo, and `Escape` -> `dismiss_active_modals()` (closing Export/Scope/Provider modals in `Edit`/`Create` without altering `Play` isolation).
- Failed `AgentPort` proposals retain the user's `ai_prompt` input intact and report a clear retry status message without corrupting workspace source files.
