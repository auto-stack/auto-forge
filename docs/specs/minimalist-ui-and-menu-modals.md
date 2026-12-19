# Minimalist Default UI & Menu-Driven Config Windows

> Spec ID: `SD-MINUI-01` (established by `PLAN-028`)

## 1. Default Launcher Minimalism (`LauncherSurfaceUi`)
- On cold open with no project argument, `LauncherSurfaceUi` presents only a minimal top bar (`AutoForge` on the left; `Projects` and `Settings` menu buttons on the right) and a centered hero container (`width: 640px`):
  1. Headline (`"What would you like to build?"`).
  2. Three-way selector (`App`, `2D Game`, `3D Game`).
  3. Single prompt input bar (`launcher-prompt`, Enter-to-create) and `Create` button (`launcher-create`).
- Project folder names default to empty and are automatically derived as clean ASCII snake_case slugs from the prompt (`sanitized_project_slug`, falling back to `*_starter`), so creators never have to fill in a folder-name field on first launch.
- Secondary Launcher workflows live in centered mutually exclusive modal windows opened from the top-right menu (`launcher-projects-modal` for opening folders / browsing all recents, and `launcher-settings-modal` for Appearance Theme/Mode, optional Folder Name override, and Provider URL/Model/API key env configuration). When non-empty recents exist and no trial card is open, at most 3 lightweight recent quick-chips appear beneath the prompt card. Pressing `Escape` (`CloseModals`) or `Save Settings` returns directly to the clean hero view.

## 2. Studio defaults

PLAN-045 supersedes the original always-visible toolbar, AI bar and automatic inspector. See [SD-TOOLKIT-01](product-only-context-toolkit.md) for product-only rendering, gestures and command access.
