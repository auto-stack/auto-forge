---
plan_id: PLAN-040
status: completed
feature_name: 3D Gameplay Loop, Dynamic VFX & 3D Level Studio · 3D 完整玩法循环、动态 VFX 与 3D 关卡工坊
author: [Antigravity]
created_at: 2026-12-17
updated_at: 2026-12-17
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-033, auto-forge/PLAN-039]
supersedes_spec_components: []
new_spec_components: [docs/specs/3d-gameplay-loop-and-studio.md]
touched_goals: []
---

# PLAN-040 · 3D Gameplay Loop, Dynamic VFX & 3D Level Studio

## 0. 变更摘要

2026-12-17 · Wave 5 第二计划（r1）。在 `PLAN-039` 提供的 3D 角色控制与物理跟随底座上，建立与 2D `TorchKeep`（`PLAN-036`）对等的完整 3D 游戏玩法状态机 `ForgeGameplay3dDoc` / `Gameplay3dRuntime`（能量水晶/文物拾取、3D 巡逻守卫碰撞与无敌帧扣血、坠落检查点、集齐解锁终点灯塔通关、Victory/GameOver 状态与 `R` 重开）、3D 爆发粒子与 `AudioEngine` SFX 联动、Play 实时 3D HUD，以及收敛在 `Studios` 菜单中的「3D Gameplay & Atmosphere Studio」编辑弹窗。

## 1. 验收标准与执行步骤

- [x] T-01 / work 在 `forge-runtime` 新增 `gameplay3d` 模块（`ForgeGameplay3dDoc` / `Gameplay3dRuntime` / `DEFAULT_GAMEPLAY3D_REL = "assets/gameplay/default.gameplay3d.json"`，`schema = "forge.gameplay3d.v1"`）：支持可收集 3D 晶体与计分、多段往返巡逻守卫与无敌闪烁扣血、检查点重生、解锁条件与终点灯塔（`GoalBeacon3d`）通关判定、`R` 键重置及确定性 3D 粒子爆发点列。
- [x] T-02 / work 将 `Gameplay3dRuntime` 的动态 3D 实例（旋转浮动水晶、脉动守卫、锁/解锁色灯塔光柱与爆发粒子块）及动态点光源脉冲接入 `View3dGpuSession` 每帧叠层渲染，联动 `AudioEngine` 播放 `pickup`/`hit`/`victory` SFX。
- [x] T-03 / work 在 `forge-studio` 实现 3D `Play` HUD 叠层（显示 `HP`、已收集水晶进度 `Relics`、当前目标提示、`Score`、`VICTORY! / GAME OVER` 与 `Press R to Restart` 浮层），支持 `Play` 模式下按 `R` 重开。
- [x] T-04 / work 遵守 `SD-MINUI-01` 极简默认界面原则，在顶部 `Studios` 菜单新增「3D Gameplay & Atmosphere Studio」弹窗（`studio_3d_modal`）：支持可视化增删/调节水晶坐标、守卫巡逻速度、HP/出生点、切换黄昏/夜空/晴空氛围光预设并一键写回 `default.gameplay3d.json` 与 `.at` 光照参数、立即联动 `Play` 试玩。
- [x] T-05 / review 编写并跑通 `crates/forge-studio/tests/plan040_3d_gameplay_and_studio.rs`（覆盖 `Gameplay3dRuntime` 规则单测、弹窗调参持久化、Studio `Play` 下收集 3 枚水晶点亮灯塔触发 `VICTORY!` 与按 `R` 重置，并在 `D:\autostack\plan-artifacts\plan-040\auto-forge\screenshots\` 输出多帧渲染 PNG 人工 `read_file` 审片）。
- [x] T-06 / merge 运行 `cargo fmt -- --check`、`cargo clippy --workspace --all-targets --no-deps -j 2 -- -D warnings` 与关联回归（`plan033`、`plan039`、`plan040`），沉淀 `docs/specs/3d-gameplay-loop-and-studio.md`（`SD-GAME3D-01`），提交并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清理开发工作树、归档本计划并更新 `docs/plans/README.md` 与 `docs/strategy/roadmap.md`，在隔离 `main` 工作树（`CARGO_INCREMENTAL=0`）完成干净复验。

## 2. 复审记录

- 2026-12-17 · stage: new · PLAN-040 r1 · outcome: pass（起草完成，待核准执行）。
- 2026-12-17 · stage: close · PLAN-040 r1 · outcome: pass（`cargo fmt -- --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings`、`forge-runtime --lib` 17/17、`plan028` 3/3、`plan033` 3/3、`plan039` 2/2、`plan040` 2/2 全绿；4 张 PNG 视觉审片通过；规范 `SD-GAME3D-01` 已沉淀并合入 `main`）。
