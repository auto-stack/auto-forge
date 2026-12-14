# Minimalist Default UI & Menu-Driven Config Windows

> Spec ID: `SD-MINUI-01` (established by `PLAN-028`)

## 1. Default Launcher Minimalism (`LauncherSurfaceUi`)
- On cold open with no project argument, `LauncherSurfaceUi` presents only a minimal top bar (`AutoForge` on the left; `Projects` and `Settings` menu buttons on the right) and a centered hero container (`width: 640px`):
  1. Headline (`"What would you like to build?"`).
  2. Three-way selector (`App`, `2D Game`, `3D Game`).
  3. Single prompt input bar (`launcher-prompt`, Enter-to-create) and `Create` button (`launcher-create`).
- Project folder names default to empty and are automatically derived as clean ASCII snake_case slugs from the prompt (`sanitized_project_slug`, falling back to `*_starter`), so creators never have to fill in a folder-name field on first launch.
- Secondary Launcher workflows live in centered mutually exclusive modal windows opened from the top-right menu (`launcher-projects-modal` for opening folders / browsing all recents, and `launcher-settings-modal` for Appearance Theme/Mode, optional Folder Name override, and Provider URL/Model/API key env configuration). When non-empty recents exist and no trial card is open, at most 3 lightweight recent quick-chips appear beneath the prompt card. Pressing `Escape` (`CloseModals`) or `Save Settings` returns directly to the clean hero view.

## 2. Default Studio Minimalism & On-Demand Panels (`StudioOverlayUi`)
- Inside an opened project, both `workbench.open` and `inspector_open` default to `false`, giving `ProductSurfaceUi` full width (`left: 24.0`, `right: 24.0` padding) between a compact top bar and a slim bottom AI bar.
- Top bar items stay concise: `Home`, `Create`, `Edit`, `Play`, `Undo`, `Redo`, plus conditional `Accept` when a preview/proposal is pending; right-side menus open `Tools` (`workbench-toggle`), `Inspector` (`inspector-toggle`), `Export` (`export-bundle-toggle`), and `Settings` (`studio-settings-toggle`).
- Right Inspector opens automatically when entering `Edit` mode, selecting an object, or hitting a scope/reset confirmation gate, or manually via `Inspector`.
- Advanced controls are housed inside menu windows:
  - `studio-settings-modal`: AutoUI Theme Family, Dark/Light/System Mode, AI Edit Scope (`Single`, `Collection`, `Rule`), and shortcut legend.
  - `studio-export-modal`: houses both Quick Target triggers (`Export AC`, `Export A2R`) and Standalone `.exe` Bundle build controls.
- Bottom AI bar omits inline Scope pills (`Single`/`Collection`/`Rule`) and the `Cancel` button unless the user is in `Edit`/selected state or an AI request is actively running. All modals dismiss cleanly on `Escape`.
