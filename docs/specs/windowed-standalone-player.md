# Windowed Standalone Player & One-Click Export (`SD-PLAYER-01`)

> Implements [PLAN-019](../plans/archive/019-windowed-standalone-player-and-one-click-export.md), superseding [standalone-product-bundler.md](standalone-product-bundler.md). Defines the cold Windows `.exe` player (`crates/forge-player`) and Studio one-click standalone bundle modal (`crates/forge-studio/src/export_modal.rs`, `crates/forge-outputs/src/bundle.rs`).

## 1. Dependency Isolation (`crates/forge-player`)

- `crates/forge-player` (`[[bin]] name = "forge-player"`, MSVC `/STACK:8388608` via `crates/forge-player/build.rs`) depends strictly on native/graphics runtime crates (`ace-core`, `ace-av`, `ace-av-core`, `ace-native`, `autographics-auto-driver`, `agp`, `glam`, `iced`, `iced_wgpu`, `image`, `winit`, `libloading`, `serde`, `serde_json`, `sha2`, `thiserror`) with **zero** dependencies on `forge-project`, `forge-runtime`, `forge-agent`, `forge-app`, `forge-outputs`, `forge-studio`, `ureq`, or `auto-lang-cli`.
- Heavy cold verification (`--verify` / legacy `--smoke`) and offscreen GPU frame rendering (`--smoke-frames <N> --smoke-out <png>`) run on spawned 8 MB stack threads.

## 2. Cold Execution Modes Across All 3 Product Shapes (`uses_av_fallback == false`)

- Resolves `bundle-manifest.json` (`forge.standalone-bundle/1`) or fallback `output-manifest.json` from `--bundle-dir` or executable directory, refusing `OutputBackend::Av` or `uses_av_fallback == true`.
- **Default launch (no `--verify` / `--smoke` / `--smoke-frames`)**: Opens a native Windows `winit` + `wgpu` window (`960x640` default, `--width`/`--height` configurable):
  - `ProductShape::WidgetApp` (`Ac` / `A2r`): renders live native text leaves and clickable handler buttons via `IcedSurface` + `WindowTarget`/`FullScreenBlit`, dispatching button presses to the loaded native DLL.
  - `ProductShape::Topdown2d` (`Ac` / `A2r`): mounts `AcAssetModule`/`A2rAssetModule` + `NeutralGfxHost`, renders `HostRow` entities via `IcedSurface` + 2D `Canvas`, and steps movement on `WASD` / Arrow keys.
  - `ProductShape::Scene3d` (`Ac` / `A2r`): mounts `PreparedLightingEnv::{load_ac, load_a2r}` on `SurfaceRuntime`, advances simulation, and presents live lit 3D frames onto `WindowTarget` via `FullScreenBlit`.
- **`--verify` (alias `--smoke`)**: Fast console verification of cold execution + optional `--report <json>` (`passed: true`, `uses_av_fallback: false`), rendering and checking non-blank output for `Scene3d`.
- **`--smoke-frames <N> --smoke-out <png>`**: Renders `N` offscreen GPU frames across all 3 shapes (`OffscreenTarget` + `IcedSurface` for App/2D, `SurfaceRuntime` for `Scene3d`), validates non-blank pixel variance, writes PNG to `<png>`, and optionally writes `--report <json>`.

## 3. `forge.standalone-bundle/1` & One-Click Studio Export Modal

- `crates/forge-outputs/src/bundle.rs` supports `ProductShape::{WidgetApp, Topdown2d, Scene3d}` on both `Ac` and `A2r`, enforcing `assert_clean_bundle_tree` (zero `.rs`, `.forge`, `memory.json`, or API credentials; zero `.at` in `WidgetApp`) and Chinese + space output paths.
- Studio top bar `export-bundle-toggle` ("Bundle .exe") opens `studio-export-modal` (`crates/forge-studio/src/export_modal.rs`), surfacing live `scan_unbound_creation_slot` / gate diagnostics, product name (`export-name-input`), `AC`/`A2R` selection (`export-backend-ac`, `export-backend-a2r`), output dir (`export-dir-input`), and `export-build-btn` / `export-close-btn`. Gate checks run before creating or writing to `output_dir` so failed gates leave zero files written.
