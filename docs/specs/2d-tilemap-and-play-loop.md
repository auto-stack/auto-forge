# 2D Real-Time Loop, Physics & TileMap/AutoTile Studio

> Spec ID: `SD-TILE2D-01` (established by `PLAN-029`)

## 1. Real-Time Fixed-Step 2D Play Loop & Physics (`forge-runtime` / `forge-studio`)
- `Play2dWorld` (`crates/forge-runtime/src/tilemap2d.rs`) constructs a deterministic `agp::physics2d::world::PhysicsWorld2d` from all visible solid cells in a loaded `ForgeTileMapDoc` plus a kinematic `player_body` sized from the primary actor (`scout` / `player`) extents.
- `FIXED_PLAY_DT = 1.0 / 60.0` drives frame-rate-independent fixed accumulation in `Play2dWorld::step_fixed(dt, move_axis, jump_pressed, speed)`, calling `PhysicsWorld2d::move_character_2d` cleanly with collision sliding/stopping and two selectable motion modes:
  - `MotionMode2d::Floating`: omni-directional top-down 2D movement.
  - `MotionMode2d::Grounded`: platformer horizontal axis with jump impulse (`jump_pressed`) and gravity acceleration.
- Windowed Studio (`WindowedStudioApp` in `crates/forge-studio/src/compositor.rs`) tracks `pressed_keys: BTreeSet<String>` across `KeyboardInput` press/release (clearing cleanly on `Focused(false)`) and steps `StudioRuntime::step_play_frame` smoothly at `60Hz` inside `RedrawRequested` when in `InteractionMode::Play`.
- `Canvas2dProgram` draws a translucent `play_hud_line` badge showing live fixed-step physics state (`PLAY 60Hz | Pos (...) | MOVE/WALL/FLOOR | Steps ... | Hits ...`), and `StudioScriptAction::StepPlay { frames, keys, dt }` provides deterministic headless regression stepping.

## 2. Minimalist TileSet Studio Modal & Floating In-Canvas Brush Bar (`forge-studio`)
- Preserving `SD-MINUI-01`, no persistent sidebars are added to default Studio view. A `Studios` menu toggle (`studio-studios-toggle`) opens `studio-studios-menu` with:
  - `TileSet Studio` (`tileset-studio-modal` via `open-tileset-studio`): configure grid size (`16px` / `32px` / `64px`), AutoTile topology (`Cardinal4` / `Blob47` via `agp::render2d::tileset::AutoTileMode`), physics mode (`TopDown` / `Platformer`), base tile selection (`#1 Grass`, `#2 Floor`, `#3 Water`, `#4 Wall`), solid collider flag (`tileset-toggle-solid`), and save to `assets/tilesets/default.tileset.json`. Dismisses on `Close` or `Escape`.
  - `TileMap Paint` (`tilemap-brush-bar` via `toggle-tilemap-paint`): floating in-canvas top bar offering `Brush`, `AutoTile`, `Erase`, `Pick` (`Eyedrop`), terrain/layer tabs (`Ground` layer 0 / `Wall` layer 1 with solid tile `#4`), `Undo` (`tilemap-undo-btn`), `Save` (`tilemap-save-btn` -> saves `assets/tilesets/default.tileset.json` + `assets/maps/default.tilemap.json` and syncs into project assets), and `Done` (`tilemap-paint-close`).
- `ForgeTileMapDoc` (`schema: "autoforge.tilemap.v1"`) computes neighbor bitmasks using `agp::render2d::autotile::{dirty_neighborhood, solve_cell, cardinal_mask, blob47_mask}` so 3x3 connected islands update corners and center fill automatically, supports Undo/Redo snapshots, and persists cleanly across reloads.
- `Canvas2dProgram::draw` renders backdrop shapes (`ground` / `floor`) first, TileMap layers sorted by `z_index` with solid-collider amber trim and autotile mask indicators second, and foreground actors/props/gizmos on top.

## 3. Standalone Cold Bundle & `forge-player.exe` Parity (`forge-outputs` / `forge-player`)
- `StandaloneBundleManifest` (`crates/forge-outputs/src/bundle.rs`) includes optional `tilemap_2d: Option<BundleTileMap2d>` (`tileset_path`, `map_path`) for `ProductShape::Topdown2d`, copying project `assets/tilesets/*.json` and `assets/maps/*.json` into staged bundles without leaking `.at` sources inside tile asset folders or adding any forbidden crate to `forge-player`.
- `forge-player` loads `PlayerTileMapDoc` and `agp::render2d::tileset::TileSetV2` directly (`ColdPhysicsWorld`), steps `agp::physics2d::world::PhysicsWorld2d::move_character_2d` in both continuous windowed `pressed_keys` `RedrawRequested` frames and `--verify` / `--smoke-frames` checks, renders z-ordered TileMap layers matching Studio (`ground` behind tilemap, solid orange borders, matching `player_tile_fill_color`), and surfaces tile count + live collision telemetry in the AutoUI top HUD.
