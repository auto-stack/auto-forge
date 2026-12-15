---
plan_id: PLAN-032
status: drafting
feature_name: Skeleton, Skinning & IK Editor · 2D/3D骨骼、蒙皮与IK编辑器
author: [Codex]
created_at: 2026-12-15
updated_at: 2026-12-15
plan_revision: 1
current_step: 0
total_steps: 7
depends_on: [auto-forge/PLAN-031]
supersedes_spec_components: []
new_spec_components: [docs/specs/skeleton-skinning-and-ik.md]
touched_goals: []
---

# PLAN-032 · Skeleton, Skinning & IK Editor

## 0. 变更摘要

2026-12-15 · Wave 4 计划（r1）。复用 `agp::render2d::skeleton2d::{Skeleton2d, Bone2d, TwoBoneIk2d, FabrikIk2d, CcdIk2d}` 与 `agp::render3d::{skinning, ik, keyframe_anim}`，提供从 `Studios` 菜单打开的 2D/3D **骨骼与蒙皮编辑器**，支持关节层级树、画布拖拽 Gizmo、2D 网格蒙皮权重分配与实时 IK 姿态预览及关键帧录制。

## 1. 验收标准与执行步骤

- [ ] T-01 / work 在 `forge-runtime` 接入 `Skeleton2d` / 3D 骨骼序列化与蒙皮网格实时求值管线。
- [ ] T-02 / work 实现 `Rig & Skinning Studio`：骨骼父子层级树、关节旋转/长度 Gizmo 编辑、蒙皮权重绑定与涂刷工具。
- [ ] T-03 / work 实现 2D/3D IK 目标拖拽点调试（TwoBone / FABRIK / CCD）并可烘焙回动画剪辑。
- [ ] T-04 / work 打通骨骼蒙皮动画在 Studio 与 `forge-player.exe` 的实时渲染。
- [ ] T-05 / review 编写并跑通 `plan032_skeleton_skinning.rs` 与骨骼/IK 视觉走查。
- [ ] T-06 / merge 沉淀 `docs/specs/skeleton-skinning-and-ik.md`（`SD-RIG-01`）并 `--no-ff` 合入 `main`。
- [ ] T-07 / merge 清树、归档并干净复验。

## 2. 复审记录

- 2026-12-15 · stage: new · PLAN-032 r1 · outcome: pass（起草完成，待前置完成后执行）。
