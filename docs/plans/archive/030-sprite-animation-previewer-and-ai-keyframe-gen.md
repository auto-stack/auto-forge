---
plan_id: PLAN-030
status: completed
feature_name: Sprite Animation Previewer & AI Keyframe Generator · 动作预览器与AI精灵关键帧生成器
author: [Codex]
created_at: 2026-12-15
updated_at: 2026-12-15
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-029]
supersedes_spec_components: []
new_spec_components: [docs/specs/sprite-animation-and-ai-keyframes.md]
touched_goals: []
---

# PLAN-030 · Sprite Animation Previewer & AI Keyframe Generator

## 0. 变更摘要

2026-12-15 · Wave 4 计划（r1）。复用 `agp::render2d::anim2d::{SpriteAnimGraph, AnimClipDef, FacingDir}`，建设从顶部 `Studios` / 选中角色呼出的**动作预览器**与 **AI 精灵动画生成器**：输入人物原图与动作描述（如“拔刀斩 6 帧”），生成统一锚点与风格的帧序列，预览播放并实时绑定到 Studio Play 与 `forge-player.exe`。

## 1. 验收标准与执行步骤

- [x] T-01 / work 在 `forge-runtime` 接入 `SpriteAnimGraph` 资产编解码（`assets/anims/*.anim.json`）与 `dt` 驱动采样切换。
- [x] T-02 / work 在 `forge-studio` 实现 `Sprite Animation Studio` 弹窗：SpriteSheet 网格切帧、逐帧/循环/倍速/洋葱皮动作预览器。
- [x] T-03 / work 实现 AI 关键帧生成器管线：基于角色图与文字提示词生成对齐关键帧序列（含离线回退合成与远端扩展接口）。
- [x] T-04 / work 扩展 `canvas2d.rs`、Studio `Play` 模式与 `forge-player` 同步按 `SpriteAnimGraph` 裁剪帧渲染角色。
- [x] T-05 / review 编写并跑通 `plan030_sprite_anim.rs` 与真机动作预览截图走查。
- [x] T-06 / merge 沉淀 `docs/specs/sprite-animation-and-ai-keyframes.md`（`SD-ANIM2D-01`）并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清树、归档并干净复验。

## 2. 复审记录

- 2026-12-15 · stage: new · PLAN-030 r1 · outcome: pass（起草完成，待 `PLAN-029` 合入后执行）。
- 2026-12-15 · stage: review · PLAN-030 r1 · outcome: pass（全套验证与 4 张真实截图目检全绿：`clippy -D warnings` 0 告警、`forge-player` 0 禁用依赖、`plan030_sprite_anim` `3/3`、`forge-runtime` `4/4`、回归套件全绿；已沉淀 `SD-ANIM2D-01` 并归档合入 `main`）。
