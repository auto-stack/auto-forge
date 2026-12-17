---
plan_id: PLAN-039
status: completed
feature_name: 3D Character Controller, AABB Physics & Follow Camera · 3D 角色控制器、AABB 物理碰撞与跟随相机
author: [Antigravity]
created_at: 2026-12-17
updated_at: 2026-12-17
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-017, auto-forge/PLAN-024, auto-forge/PLAN-038]
supersedes_spec_components: []
new_spec_components: [docs/specs/3d-physics-and-follow-camera.md]
touched_goals: []
---

# PLAN-039 · 3D Character Controller, AABB Physics & Follow Camera

## 0. 变更摘要

2026-12-17 · Wave 5 第一计划（r1）。为原生 `view-3d` GPU 管线补齐 `Play` 模式所需的真实 3D 运动底座：在 `forge-runtime` 新增 `Play3dWorld`（`60fps` 固定步长、`WASD` 朝向移动、`Space` 跳跃与重力、3D AABB 地面/平台/墙体滑动碰撞、坠落平台安全复位），为 `View3dGpuSession` 扩展每帧动态实例化渲染叠层（渲染 3D 主角模型与脚底阴影）及第三人称平滑跟随相机，并在 `forge-studio` 接通 `Play` 模式下 3D 键盘步进与 `F5` / `Escape` 退出重置状态。

## 1. 验收标准与执行步骤

- [x] T-01 / work 在 `forge-runtime` 新增 `physics3d` 模块（`Play3dWorld`、`ColliderBox3d`、`Player3dState`、`FIXED_PLAY_DT = 1/60`）：支持从 `ObservedLightingEnvScene` 静态原语（`box`/`cylinder`/地面）自动抽取 3D AABB 碰撞体，实现重力积分、`Space` 跳跃与土狼时间、XZ 轴分轴滑动碰撞、平台落脚判定及坠落界外复位。
- [x] T-02 / work 扩展 `crates/forge-runtime/src/view3d_gpu.rs`：支持动态运行时 `DynamicVisual3d` 列表注入到每帧 `LightingEnvFrame` 渲染批次（不修改 `.at` 源码且保持 `View3dGpuSession` 既有静态/GLB 与 Edit 拾取兼容），并在 `Play` 模式下驱动第三人称平滑跟随相机（`orbit yaw` + 阻尼跟随）渲染主角与接触阴影。
- [x] T-03 / work 在 `forge-studio`（`studio_app.rs` / `compositor.rs`）接通 `ProjectProfileKind::View3d` 下的 `Play` 主循环：进入 `Play`（工具栏或 `F5`）初始化 `Play3dWorld`，实时响应 `WASD`/方向键/`Space` 移动跳跃，同步平滑跟随相机渲染真 `wgpu` 画面，支持 `StudioScriptAction::StepPlay` 驱动无头 3D 物理测试。
- [x] T-04 / work 确保 `Edit` 与 `Play` 模式严格边界：`Play` 中禁止误触发 3D Gizmo 拖拽与源码改写，切回 `Create`/`Edit`（`Escape` / `F5`）时清理按键集合并将视口复原到编辑态相机与原始场景状态。
- [x] T-05 / review 编写并跑通 `crates/forge-studio/tests/plan039_3d_physics_and_camera.rs`（涵盖 `Play3dWorld` 平台站立/跳跃上台/撞墙止步/坠落复位单测，以及 Studio `Play` 模式真 GPU 多帧移动、跳跃与跟随相机视角变化 PNG 视觉审片，保存至 `D:\autostack\plan-artifacts\plan-039\auto-forge\screenshots\` 并人工 `read_file` 检视）。
- [x] T-06 / merge 运行 `cargo fmt -- --check`、`cargo clippy --workspace --all-targets --no-deps -j 2 -- -D warnings` 与全量关联回归（`plan011`、`plan017`、`plan024`、`plan025`、`plan039`），沉淀 `docs/specs/3d-physics-and-follow-camera.md`（`SD-PHYS3D-01`），提交并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清理开发工作树、归档本计划并更新 `docs/plans/README.md` 与 `docs/strategy/roadmap.md`，在隔离 `main` 工作树（`CARGO_INCREMENTAL=0`）完成干净复验。

## 2. 复审记录

- 2026-12-17 · stage: new · PLAN-039 r1 · outcome: pass（起草完成，待核准执行）。
- 2026-12-17 · stage: close · PLAN-039 r1 · outcome: pass（`T-01`–`T-07` 全项完成并独立复审通过：`fmt`/`clippy -D warnings` 0 警告、`forge-runtime` 16/16、`plan011_view3d_gpu` 4/4、`plan024` 4/4、`plan025` 2/2、`plan036` 2/2、`plan038` 2/2、`plan039` 2/2，4 张 3D Edit/Play/Debug 实机截图视觉审片通过，已沉淀 `SD-PHYS3D-01` 并归档）。
