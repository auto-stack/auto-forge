---
plan_id: PLAN-033
status: drafting
feature_name: FX, 2D Lighting, InputMap & Play Debug Overlay · 粒子光影、键位映射与Play调试叠层
author: [Codex]
created_at: 2026-12-15
updated_at: 2026-12-15
plan_revision: 1
current_step: 0
total_steps: 7
depends_on: [auto-forge/PLAN-029]
supersedes_spec_components: []
new_spec_components: [docs/specs/fx-inputmap-and-debug-overlay.md]
touched_goals: []
---

# PLAN-033 · FX, 2D Lighting, InputMap & Play Debug Overlay

## 0. 变更摘要

2026-12-15 · Wave 4 计划（r1）。补齐 Godot 风格的氛围表现与开发调试工具：接入 `agp::render2d::{particles2d, lighting2d}` 与 `agp::render3d::particles`，新增 `InputMap` 动作键位映射弹窗、游戏事件触发音效/BGM 绑定，以及可一键开关的 `Play` 模式调试叠层（FPS、实体/碰撞箱轮廓、变量实时监视）。

## 1. 验收标准与执行步骤

- [ ] T-01 / work 实现 `InputMap` 动作映射资产与运行时查询（键盘/鼠标动作触发）。
- [ ] T-02 / work 接入游戏运行时事件驱动的 `AudioEngine` SFX/BGM 触发与冷包音频播放。
- [ ] T-03 / work 实现 `FX & Lighting Studio` 弹窗：2D/3D 粒子发射器调参、环境光与点光源配置。
- [ ] T-04 / work 实现可切换的 `Play Debug` 叠层（FPS、实体数、物理碰撞箱轮廓、状态变量监视）。
- [ ] T-05 / review 编写并跑通 `plan033_fx_and_debug.rs` 与真机视觉走查。
- [ ] T-06 / merge 沉淀 `docs/specs/fx-inputmap-and-debug-overlay.md`（`SD-FXDBG-01`）并 `--no-ff` 合入 `main`。
- [ ] T-07 / merge 清树、归档并干净复验。

## 2. 复审记录

- 2026-12-15 · stage: new · PLAN-033 r1 · outcome: pass（起草完成，待前置完成后执行）。
