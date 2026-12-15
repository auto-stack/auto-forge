# Sprite Animation Previewer & AI Keyframe Generator

> Spec ID: `SD-ANIM2D-01` (established by `PLAN-030`)

## 1. Unified Sprite Animation Asset & State Machine (`forge-runtime::sprite_anim2d`)
- `ForgeSpriteAnimDoc` (`schema: "autoforge.anim2d.v1"`, saved at `assets/anims/default.anim.json`) binds a spritesheet PNG path, grid cell dimensions (`cell_width`, `cell_height`), foot anchor (`[0.5, 0.85]`), `default_state`, optional `source_prompt`, and directional/state clips (`AnimClipDef`) consumed by `agp::render2d::anim2d::SpriteAnimGraph`.
- `SpriteAnimGraph` steps at continuous scaled `dt`, supports automatic West/NorthWest/SouthWest horizontal mirroring (`FacingDir::mirrored_source`), triggers frame-locked `AnimNotifyEvent` notifications, and crops clean single frames via `extract_frame_rgba(sheet, rect, flip_x)`.

## 2. Minimalist Sprite Anim Studio & AI Keyframe Pipeline (`forge-studio`)
- Accessible from top bar `Studios` -> `Sprite Anim` (`open-anim-studio`), opening centered modal `anim-studio-modal` (preserving `SD-MINUI-01` minimalist defaults and dismissing on `Escape`).
- **Action Previewer (`AnimPreviewCanvas`)**: displays a 16px dark checkerboard stage, yellow foot-anchor crosshair, previous/next translucent onion-skin ghost frames flanking center (`anim-onion-toggle`), horizontal frame strip thumbnails, speed presets (`0.5x` / `1.0x` / `2.0x`), Play/Pause & single-frame stepping (`<` / `>`), and one-click grid slicing (`Slice 4x2` / `Slice 6x1`).
- **AI Keyframe Generator (`KeyframeGenPort` / `DeterministicKeyframeSynthesizer`)**: derives character palette/silhouette from the base character frame and synthesizes `N` (`4` / `6` / `8`) foot-anchor-aligned pose & action keyframes (English & Chinese prompt intent routing: slash, jump, run, cast, idle) into `assets/sprites/generated_action.png`, automatically wiring `walk` / `idle` clips with peak-frame `"hit_frame"` notifies and syncing into project assets.
- Studio 2D `Play` (`StepPlay` / `WindowedStudioApp`) drives `play_anim_graph` by movement vector (`FacingDir::from_delta`), overrides the raw spritesheet on `scout`/`player` with the active cropped animation frame, and reports `Anim <state>#<frame>` in the Play HUD.

## 3. Standalone Cold Bundle & `forge-player.exe` Parity (`forge-outputs` / `forge-player`)
- `StandaloneBundleManifest` includes `sprite_anim_2d: Option<BundleSpriteAnim2d>` (`anim_path`, `spritesheet_path`), staging `assets/anims/*.json` and `assets/sprites/*.png` cleanly into standalone cold bundles.
- `forge-player` (`ColdSpriteAnim`) steps `agp::render2d::anim2d::SpriteAnimGraph` during both windowed `RedrawRequested` and offscreen `--smoke-frames`, renders cropped/mirrored actor frames in `PlayerCanvas2d`, shows `Anim <state>#<frame>` in the AutoUI HUD bar, and keeps zero `forge-*`, `ureq`, or `auto-lang-cli` dependencies.
