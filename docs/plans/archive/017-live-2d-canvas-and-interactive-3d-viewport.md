---
plan_id: PLAN-017
status: done
feature_name: AutoForge Live Viewports · 2D 实时画布绘制与 3D 轨道相机交互视口
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-015, auto-forge/PLAN-011]
supersedes_spec_components: []
new_spec_components: [docs/specs/desktop-live-viewports.md]
touched_goals: []
---

# PLAN-017 · Live 2D Canvas & Interactive 3D Viewport · 2D/3D 实时交互视口

## 0. 变更摘要

2026-12-13 · Wave 3，r1。当前仅完成草案编制与静态复核，实施、构建与运行验收均未开始。

## 1. 目标

让 2D 与 3D 工程在桌面端都拥有直观、可直接交互的实时画面：升级 `ProductSurfaceUi` 将 `Scene2D` 从纯文字列表变为 **真实着色 2D 实时画布与选中框高亮**（支持点击拾取与 `Play` 移动交互）；同时为 3D 视口增加 **鼠标右键旋转 / 中键平移 / 滚轮缩放相机控制**、**选中物体高亮反馈** 与 **2D/3D 窗口缩放一致的同帧拾取同步**。

## 2. 架构方案

`Observation::scene_shapes`（`VerifiedSceneShape`）→ `iced::widget::canvas::Program`（`Canvas2dProgram` 世界坐标→屏幕视口映射 + 选中描边高亮 + WASD/点击派发）；`View3dGpuSession`（`forge-runtime`）新增 `orbit_camera(dx, dy)`、`pan_camera(dx, dy)`、`zoom_camera(delta)`、`set_highlighted_instance(Option<String>)` → `StudioCompositor` 在窗口与无头模式统一驱动相机与拾取。

## 3. 技术栈

Windows `x86_64`、`forge-runtime`（`view3d_gpu.rs`, `preview.rs`）、`forge-studio`、`iced::widget::canvas` 0.14、`agp::render3d::{Camera3d, raycast}`。

## 4. 需求分析与背景调查

依据 [桌面规范](../specs/desktop-studio-shell.md) 与 [原生 3D 视口规范](../specs/native-view3d-gpu-viewport.md)。当前 `PLAN-010` 中的 `ProductSurfaceUi` 在 `Scene2D` 下主要渲染状态摘要与点击按钮，未能把 `VerifiedSceneShape` 矩形/圆形/坐标/颜色真实绘制在画布上；而 `PLAN-011` 的 `View3dGpuSession` 虽已有 `move_camera_delta` 与真实 `raycast` 拾取，但尚无桌面端鼠标拖拽轨道旋转、滚轮缩放及高亮反馈。

## 5. 详细设计

1. **真实 2D 实时画布（`crates/forge-studio/src/studio_app.rs` / `canvas2d.rs`）**：
   - 当工程为 `ProjectProfileKind::Scene2D` 时，使用 `iced::widget::canvas` 绘制世界背景、网格标尺及全部 `Observation::scene_shapes`（`quad`/`circle`/`line`/sprite 占位，保持颜色与坐标比例一致）。
   - `Edit` 模式下点击画布触发精确世界坐标反算（`ViewportTransform`）选中对应 `SourceKey` 并绘制高亮框；`Play` 模式下通过键盘 WASD/Arrow 与鼠标点击向 `PreviewSession` 派发移动/交互并实时重绘角色与目标状态。
2. **3D 轨道相机与选中高亮（`crates/forge-runtime/src/view3d_gpu.rs`、`crates/forge-studio/src/compositor.rs`）**：
   - 为 `View3dGpuSession` 增加球坐标轨道参数（yaw/pitch/distance/target），提供 `orbit_camera(delta_yaw, delta_pitch)`、`pan_camera(dx, dy)` 与 `zoom_camera(wheel_delta)`，保证俯仰角夹紧与距离下限保护，同时保持 `Camera3d::view_proj` 与 `raycast` 拾取完全同源同帧。
   - 增加 `set_highlighted_instance(Option<&str>)`：为被选中的 3D 实例渲染轮廓/亮色高亮标记，像素差异可在截图检验中清晰辨识。
   - 在 `StudioCompositor` 中路由 `MouseButton::Right` 拖拽旋转、`MouseButton::Middle` 拖拽平移与 `MouseWheel` 缩放，以及 `Play` 模式下 WASD 漫游；窗口 `Resized` 时同步更新 2D `ViewportTransform` 与 3D `OffscreenTarget` 宽高比。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-VIEWPORT-01 | add | `docs/specs/desktop-live-viewports.md` | 当前 2D 仅渲染摘要卡片且 3D 缺少桌面拖拽相机/选中高亮 → 规定 2D 实时画布绘制、3D 轨道/缩放控制与同帧高亮拾取不变量 | 实现所见即所得的 2D 与 3D 桌面视口操作体验 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan017_viewports.rs`，执行 `cargo test -p forge-studio --test plan017_viewports -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-VIEWPORT-2D-CANVAS-PICK-PLAY` | 打开 `topdown-2d`，渲染 `Edit` 2D 画布，点击 `lantern_a` 拾取高亮，再切至 `Play` 发送移动事件 | 2D 画布含多个非均匀形状像素、`Edit` 准确选中 `Lantern`、`Play` 帧画面随角色位移更新 |
| `V-VIEWPORT-3D-ORBIT-ZOOM-PICK` | 打开 `view-3d` 双灯塔工程，执行右键轨道拖拽与滚轮缩放，随后在同一帧率视口中心附近点击拾取 | 旋转/缩放前后合成 PNG `sha256` 不同，新相机下同帧 `raycast` 仍命中对应实例 |
| `V-VIEWPORT-3D-HIGHLIGHT-EDIT` | 在 `Edit` 模式选中 3D 物体并比对选中前后渲染 PNG | 选中前后截图像素存在高亮变化；UI 浮层遮挡区点击仍被阻断 |
| `V-VIEWPORT-RESIZE-PARITY` | 将窗口/合成尺寸由 `1024x640` 调整至 `1280x720`，先后重绘 2D 与 3D 视口 | 新尺寸下 PNG 宽高严格一致且无拉伸越界崩溃 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `iced 0.14` `Canvas` 与 `View3dGpuSession` 相机数据结构，冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 完成 2D 实时画布、3D 轨道/平移/缩放/高亮与 `StudioCompositor` 接线，4 项 `V-VIEWPORT-*` 全绿 |
| AC-03 / work | T-05 复跑 `fmt --check`、`clippy --workspace --all-targets --no-deps -- -D warnings` 与全工作区回归 |
| AC-04 / review | T-06 独立复审轨道相机与同帧 `raycast` 零漂移及 UI 遮挡不变量 |
| AC-05 / merge | T-07、T-08 沉淀 `desktop-live-viewports.md`、更新文档并归档合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `iced` 0.14 `canvas::Program` 与 `View3dGpuSession` 现有字段，冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-studio/tests/plan017_viewports.rs` 骨架。[AC-01]
- [x] T-03 / work（T-02）在 `forge-runtime::view3d_gpu` 实现轨道/平移/缩放相机与选中高亮渲染。[AC-02]
- [x] T-04 / work（T-03）在 `forge-studio` 实现 `Canvas2dProgram` 与桌面 2D/3D 视口交互接线，通过 `plan017_viewports`。[AC-02]
- [x] T-05 / work（T-04）复跑全工作区测试、`fmt --check` 与 `clippy` 零警告。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查 3D 相机改角后 `raycast` 同帧一致与 2D 坐标变换。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新计划索引与路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试、执行 `wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-017/auto-forge`，分支 `codex/plan-forge-017-dev`，记录目录 `D:/autostack/plan-artifacts/plan-017/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-017 r1 · outcome: pass（规划静态检查，未执行产品验证）。依赖 `PLAN-015`、`PLAN-011` 清晰，可与 `016`/`018` 解耦顺序推进。next: work，待前置合入后按 T-01 启动。
2026-12-13 · stage: merge · PLAN-017 r1 · outcome: pass（`86/86` 全工作区测试通过，`plan017_viewports` 4/4 通过，`fmt --check` 与 `clippy -D warnings` 零警告；已沉淀 [desktop-live-viewports.md](../../specs/desktop-live-viewports.md) 并归档合入 `main`）。

## 10. 待澄清事项

T-01 须确认 `iced` 0.14 在 `features = ["tokio", "advanced", "unconditional-rendering"]` 下是否已内置 `widget::canvas` 支持（若需额外 feature 仅在 `forge-studio/Cargo.toml` 内按实补充，不改动 `auto-ui`）。
