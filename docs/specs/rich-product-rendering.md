# Rich Product Rendering, 2D Sprites, Audio & Interactive 3D Player

> PLAN-046 更新。默认画面、物理时钟和 3D 交付入口以[产品界面和独立运行规范](clean-product-surfaces.md)为准，以下保留历史验收记录。

> Spec ID: `SD-RICHRENDER-01` (established by `PLAN-022`)

## 1. Recursive App Control Tree (`VerifiedWidgetElement` & `view_tree`)
- `forge-runtime::language` and `PreviewSession` extract the full recursive UI element tree (`col`, `row`, `text`, `input`, `button`, plus nested `children`, `placeholder`, `bind_field`, `text_index`, `onclick_msg`).
- Studio `ProductSurfaceUi` and standalone `forge-player::PlayerIcedUi` render the full layout tree with distinct `button` click IDs, live `input` drafts synced to the runtime, and all dynamic `text` bindings instead of collapsing controls into a single summary button.

## 2. 2D PNG Sprite Rendering & Generic Node Discovery
- `forge-studio` and `forge-player` enable `iced = { version = "0.14.0", features = ["canvas", "image"] }`, decode project `assets/*.png` images into `iced::widget::image::Handle` tiles, and render sprite-backed shapes in `Canvas2dProgram` / `PlayerCanvas2d` with geometric rectangle fallback when no texture is bound.
- `forge-runtime::topdown::discover_2d_components`, `forge-outputs::{ac, a2r}`, and `forge-player` dynamically discover the primary 2D scene node and optional helper/target component from `AgePackageDescription::components` while excluding `pac.at` manifest files from source module compilation, supporting arbitrary user component names (e.g., `Hero`/`Gem`) while keeping `Scout`/`Lantern` fixtures compatible.

## 3. OGG/WAV Audio Integration
- Both Studio (`Workbench -> Assets` `asset-play-{idx}` audition + `set_audio_engine_for_test` hook) and `forge-player` integrate `agp::audio::AudioEngine` (powered by `kira` + `symphonia`), automatically falling back cleanly when no audio hardware is available and returning explicit decode errors on corrupt audio without crashing.

## 4. Standalone `forge-player` 3D Interaction & `--send`
- `forge-player` supports repeatable `--send <msg>` arguments in `--verify`, `--smoke-frames`, `Widget`, and `Scene3d` modes.
- Windowed `Scene3d` mode supports right-drag orbit rotation, `WASD`/Arrow camera movement (`set_camera_pose_override`), and `Space`/`Enter` message dispatch (`Sunset` / `Pulse` / `Action`), while preserving ZERO authoring/LLM/toolchain crate dependencies in `cargo tree -p forge-player --prefix none`.
