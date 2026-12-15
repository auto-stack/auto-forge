---
plan_id: PLAN-029
status: completed
feature_name: 2D Real-Time Loop, Physics & TileMap/AutoTile Studio · 2D实时主循环、物理碰撞与TileMap/AutoTile工坊
author: [Codex]
created_at: 2026-12-15
updated_at: 2026-12-15
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-022, auto-forge/PLAN-024, auto-forge/PLAN-028]
supersedes_spec_components: []
new_spec_components: [docs/specs/2d-tilemap-and-play-loop.md]
touched_goals: []
---

# PLAN-029 · 2D Real-Time Loop, Physics & TileMap/AutoTile Studio

## 0. 变更摘要

2026-12-15 · Wave 4 首个实施计划（r1）。打通 2D 真正可玩的底层闭环：将 `agp` 已有的 `PhysicsWorld2d`、`CharacterBody2d`、`TileSetV2` 与 `autotile`（`Blob47` / `Cardinal4`）接入 `forge-runtime` / `forge-studio` / `forge-player`，实现 `60fps` 连续 `dt` 主循环、菜单呼出的 TileSet 制作器以及直接集成在 2D 画布里的 TileMap/AutoTile 笔刷条。

## 1. 目标与核心交付

1. **连续 `60fps` 2D 物理主循环（Studio + `forge-player`）**：
   - 将原先“按键才单步跳 `dt=0.25`”升级为窗口持续刷新的固定步长 `1/60s` 物理循环（跟踪 `pressed_keys` 按键集合），驱动 `agp::physics2d::world::PhysicsWorld2d` 与 `CharacterBody2d`（支持俯视角 `Floating` 与平台跳跃 `Grounded` 重力模式），并支持固体 Tile 碰撞阻挡。
2. **TileSet 制作器弹窗 + 画布内嵌 TileMap/AutoTile 笔刷**：
   - 保持 `SD-MINUI-01` 极简默认界面：顶栏仅通过 `Studios` 菜单打开 `TileSet Studio` 弹窗或开启画布内嵌 `tilemap-brush-bar`（`Brush` / `AutoTile` / `Erase` / `Eyedrop` / `Layer` / `Undo` / `Save`）。
   - 复用 `agp::render2d::autotile::{dirty_neighborhood, solve_cell}` 在绘制时实时更新 3x3 邻域位掩码，并将 `TileSetV2` 与 `ForgeTileMapDoc` 保存为工程 `assets/` JSON，支持 Undo/Redo。
3. **独立冷包零 `.at` 同源运行**：
   - 扩展 `StandaloneBundleManifest`（`BundleTileMap2d`），使导出的独立 `forge-player.exe` 加载并渲染多层 TileMap、跑同一套 `PhysicsWorld2d` 碰撞主循环，同时维持 `forge-player` 零禁用依赖。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-TILE2D-01 | add | `docs/specs/2d-tilemap-and-play-loop.md` | 此前 2D 仅单步键盘移动且无 TileMap/碰撞 → 接入 `PhysicsWorld2d` + `CharacterBody2d` `60fps` 主循环、TileSet 制作器弹窗与画布内嵌 `Blob47`/`Cardinal4` AutoTile 笔刷，并冷包同源运行 | 构建 2D 真正可玩的核心引擎与地图编辑器基座 | AC-01..AC-05 |

## 2. 验收标准与执行步骤

- [x] T-01 / work（前置）在独立三仓 worktree `D:\autostack\.wt\forge-029` 验证 `agp::physics2d` 与 `agp::render2d::{tileset, autotile}` 公共接口（只读 `auto-lang`/`auto-ui`）。
- [x] T-02 / work（T-01）在 `crates/forge-runtime/src/tilemap2d.rs` 实现 `ForgeTileMapDoc`、默认 `TileSetV2`（含 `Blob47`/`Cardinal4` 与 `solid` 墙体）、AutoTile 绘制/擦除与 `Play2dWorld` 固定步长碰撞求解及单测。
- [x] T-03 / work（T-02）实现 `crates/forge-studio/src/tilemap_studio.rs`、扩展 `canvas2d.rs` 分层与网格/碰撞绘制，并在 `studio_app.rs`/`compositor.rs` 接入 `Studios` 菜单、`TileSet Studio` 弹窗、画布 `tilemap-brush-bar` 与连续 `Play` 帧循环。
- [x] T-04 / work（T-02, T-03）扩展 `crates/forge-outputs/src/bundle.rs`（`BundleTileMap2d`）及 `crates/forge-player/src/{main.rs, runtime_ui.rs}`，打通冷包渲染、连续 `dt` 碰撞循环与 `cargo tree -p forge-player` 零禁用依赖守护。
- [x] T-05 / work（T-03, T-04）编写并跑通 `crates/forge-studio/tests/plan029_tilemap_and_play_loop.rs` 及回归测试（`fmt --check`、`clippy -D warnings`）。
- [x] T-06 / review（T-05）抓取并逐张目检 `TileSet Studio` 弹窗、AutoTile 画布刷图、Studio 60fps 碰撞与 `forge-player` 4 张真实截图，修补视觉问题。
- [x] T-07 / merge（T-06）沉淀 `docs/specs/2d-tilemap-and-play-loop.md`、更新台账/路线图并 `--no-ff` 合入 `main`。
- [x] T-08 / merge（T-07）`wt-guard.ps1` 清树、归档本计划并在游离 `main` worktree 上完成干净复验。

## 3. 复审记录

- 2026-12-15 · stage: new · PLAN-029 r1 · outcome: pass（Wave 4 首个计划起草完成，立即进入实施）。
- 2026-12-15 · stage: review · PLAN-029 r1 · outcome: pass（全套验证与 4 张真实截图目检全绿：`clippy -D warnings` 0 告警、`forge-player` 0 禁用依赖、`plan029_tilemap_and_play_loop` `3/3`、`forge-runtime` `2/2`、回归套件 `plan022`/`024`/`026`/`027`/`028`/`012`/`019` 全绿；已沉淀 `SD-TILE2D-01` 并归档合入 `main`）。
