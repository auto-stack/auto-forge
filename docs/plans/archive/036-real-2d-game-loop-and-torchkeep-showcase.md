---
plan_id: PLAN-036
status: completed
feature_name: Real 2D Gameplay Loop & TorchKeep Showcase · 2D 完整玩法闭环与 TorchKeep 小游戏实战
author: [Antigravity]
created_at: 2026-12-16
updated_at: 2026-12-16
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-029, auto-forge/PLAN-031, auto-forge/PLAN-033, auto-forge/PLAN-035]
supersedes_spec_components: []
new_spec_components: [docs/specs/2d-gameplay-loop-and-showcase.md]
touched_goals: []
---

# PLAN-036 · Real 2D Gameplay Loop & TorchKeep Showcase

## 0. 变更摘要

2026-12-16 · Wave 4.5 第二计划（r1）。在 `PLAN-029`–`033` 已具备 TileMap/物理、精灵动画、捏脸换装、粒子光影与 SFX 的基础上，补齐真正可游玩的 2D 小游戏最后一公里（收集物、巡逻伤害实体、终点通关门、胜负重开、Play 平滑相机跟随与 HUD），并通过实战打造完整 2D 小游戏「TorchKeep（地牢寻宝冒险）」并导出独立 `torchkeep.exe` 通关验证。

## 1. 验收标准与执行步骤

- [x] T-01 / work 扩展 `forge-runtime` 2D 实时玩法状态机（`Gameplay2dState` / `gameplay2d.json`）：支持收集物（金币/宝箱/钥匙拾取计数并触发粒子爆发与 SFX）、巡逻碰撞敌人与无敌闪烁扣血、终点传送门通关判定、胜负状态机及一键重开（`R`）。
- [x] T-02 / work 在 `forge-studio`（`canvas2d.rs` / `studio_app.rs`）接入 Play 模式平滑相机跟随主角、游戏内 HUD（HP、金币/进度、目标提示、Victory/GameOver 重开浮层），并确保 TileMap 笔刷/换装/光影微调后无缝联动 Play 试玩。
- [x] T-03 / work 在 `forge-outputs/src/bundle.rs` 与 `forge-player/src/main.rs` 同源封装 `BundleGameplay2d` 并运行完全一致的 60fps 拾取/伤害/通关/重开/HUD/相机跟随逻辑（严格保持 `forge-player` 零禁用依赖）。
- [x] T-04 / work 端到端实战打造「TorchKeep（地牢寻宝冒险）」完整 2D 小游戏：一句话 Prompt 生成 → 在 Studio 使用 TileMap/AutoTile 修地形、Wardrobe 换装、FX & Lighting 调火把光影与粒子、AI Bar 增改需求 → 导出独立 `torchkeep.exe` → 冷启动实机收集通关并人工核验截图。
- [x] T-05 / review 编写并跑通 `crates/forge-studio/tests/plan036_torchkeep_2d_showcase.rs`（含 Studio Edit/Play 与独立 `torchkeep.exe` 多帧截图核验及 `cargo tree -p forge-player --depth 1` 审计）。
- [x] T-06 / merge 沉淀 `docs/specs/2d-gameplay-loop-and-showcase.md`（`SD-GAME2D-01`），提交并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清理工作树、归档计划并在隔离 `main` 工作树干净复验。

## 2. 复审记录

- 2026-12-16 · stage: new · PLAN-036 r1 · outcome: pass（起草完成，待核准执行）。
- 2026-12-16 · stage: closeout · PLAN-036 r1 · outcome: pass（`fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 零禁用依赖、`forge-runtime` 13/13、`plan029` 3/3、`plan031` 3/3、`plan033` 3/3、`plan035` 4/4、`plan036` 2/2 全绿；4 张 Studio/Player 实机截图经 `read_file` 人工审阅并打磨定稿；修复 `forge-player::topdown_source_pairs` `file_stem` 模块名对齐；沉淀 `SD-GAME2D-01`，归档并合入 `main`）。
