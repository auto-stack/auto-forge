---
plan_id: PLAN-020
status: done
feature_name: AutoForge Windowed Pointer Routing · 真窗口指针分流、视口点选与工具栏收口
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-017, auto-forge/PLAN-019]
supersedes_spec_components: []
new_spec_components: [docs/specs/windowed-pointer-routing.md]
touched_goals: []
---

# PLAN-020 · Windowed Pointer Routing & Toolbar Cleanup · 真窗口指针分流、视口点选与工具栏收口

## 0. 变更摘要

2026-12-13 · Wave 3.5 首计划，r1。打通真 Windows `winit` 窗口下鼠标单接收者分流、`Create`/`Edit`/`Alt+Click` 2D/3D/App 视口拾取，并清除顶部工具栏残留的占位导出状态逻辑。

## 1. 目标

解决桌面真窗口目前在 `Create`/`Edit` 模式下把全部鼠标事件吞给 `studio_surface` 的问题：用 `overlay_occluder_rects` 在真实窗口事件循环里严格执行“一个点击只有一个接收者”，让创作者在桌面窗口内直接点击运行中产品、用 `Edit` 或 `Alt+Click` 点选 2D/3D/App 对象，并让顶栏 `Export AC` / `Export A2R` 直接打开配置妥当的一键导出弹窗。

## 2. 架构方案

`WindowedStudioApp` (`MouseInput` Pressed/Released + `ModifiersChanged::ALT`) → `StudioCompositor::route_window_left_click(&mut self, &mut StudioRuntime, logical_pt, alt_held) -> WindowClickOutcome`（检查 `overlay_drawn` → 检查 `overlay_occluder_rects` → 按 `Edit`/`Create+Alt`/`Create` 分流至 `studio_surface`、`product_surface` 或 2D/3D/App 拾取）→ 按按下时锁定的单接收者路由直至释放与 `RedrawRequested` 双面独立投递。

## 3. 技术栈

Windows `x86_64`、`winit` 0.30、`iced` 0.14、`forge-studio`、`forge-runtime`。

## 4. 需求分析与背景调查

依据 [交互模型](../design/interaction-model.md#L11-L20)、[实时视口规范](../specs/desktop-live-viewports.md) 与 [独立窗口规范](../specs/windowed-standalone-player.md)。`execute_workspace_script_step` 已有 `overlay_occluder_rects` 与 `pick_at_logical_point` 逻辑，但 `WindowedStudioApp::window_event` 尚未复用，且 `StudioOverlayMsg::{ExportAc, ExportA2r}` 仍只更新状态文本而未弹出 `studio-export-modal`。

## 5. 详细设计

1. **统一真窗口左键路由函数（`crates/forge-studio/src/compositor.rs`）**：
   - 定义 `WindowClickOutcome::{ProductSurface, StudioOverlay, Picked3d { instance }, Picked2d { instance }, PickedUi { selected }}` 与按下锁定的 `ActivePointerTarget::{ProductSurface, StudioOverlay, ViewportPick}`。
   - 当 `!runtime.overlay_drawn()`（`Play` 模式）时只路由给 `ProductSurface`；当点中 `overlay_occluder_rects` 内任意面板（顶栏、左抽屉、右侧检查器、底部 AI 栏、范围弹窗、导出弹窗）时只路由给 `StudioOverlay`；空白视口在 `Edit` 或 `Create + Alt` 下执行真实 3D (`raycast`) / 2D (`pick_shape_at_logical` + `click_at`) / App 拾取，在普通 `Create` 模式下直接转发给 `ProductSurface` 并清空互斥通道事件。
   - 在切换模式、窗口失焦或 `HostEscape` 时重置 `ActivePointerTarget` 与拖拽状态。
2. **工具栏 `Export AC` / `Export A2R` 统一收口（`crates/forge-studio/src/studio_app.rs`）**：
   - `StudioOverlayMsg::ExportAc` / `ExportA2r` 直接展开 `export_modal.open = true` 并预选 `OutputBackend::Ac` / `A2r` 及触发门禁检查（保留状态文本更新以兼容旧回归）。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-WINROUTE-01 | add | `docs/specs/windowed-pointer-routing.md` | 当前 `WindowedStudioApp` 仅脚本通道校验遮挡且 Create/Edit 未穿透点选产品/场景 → 规定真窗口事件循环按遮挡矩形与 `Alt+Click`/模式做严格单接收者分流 | 让创作者直接在真 Windows 窗口完成点击创作与拾取 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan020_window_routing.rs`，执行 `cargo test -p forge-studio --test plan020_window_routing -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `v_window_occluder_blocks_viewport_click` | 打开 3D/App 工程并点击 `studio-toolbar` / `studio-inspector` 遮挡区内坐标 | `route_window_left_click` 返回 `StudioOverlay`，产品事件计数与 3D 选中均不变 |
| `v_window_create_mode_clicks_product_and_alt_picks` | `Create` 模式下左键点产品区、随后 `Alt+Click` 点对象 | 普通点击走 `ProductSurface` 触发业务操作；`Alt+Click` 执行拾取不触发按钮 |
| `v_window_edit_mode_picks_2d_and_3d` | `Edit` 模式下分别在 `Scene2D` 与 `View3d` 空白视口点击目标及空白/天空 | 命中同步更新检查器与高亮，点击空白/天空清除选中与高亮 |
| `v_window_export_buttons_open_modal_with_backend` | 点击顶栏 `export-ac` 与 `export-a2r` | 打开 `studio-export-modal` 并正确切换预设后端且刷新门禁状态 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `WindowedStudioApp` 与 `overlay_occluder_rects` 坐标变换（含 DPI scale），冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 完成真窗口单接收者指针路由、`Export AC/A2R` 收口及 4 项验证用例 |
| AC-03 / work | T-05 复跑 `fmt --check`、`clippy -D warnings` 与 `forge-studio` 全回归 |
| AC-04 / review | T-06 独立复核“一个点击只有一个接收者”与模式切换清理捕获状态 |
| AC-05 / merge | T-07、T-08 沉淀 `windowed-pointer-routing.md`、更新台账并 `--no-ff` 合入 `main` |

## 8. 执行步骤

- [x] T-01 / work（前置）核对 `WindowedStudioApp` 左键与逻辑坐标映射契约并冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-studio/tests/plan020_window_routing.rs` 骨架。[AC-01]
- [x] T-03 / work（T-02）实现 `StudioCompositor::route_window_left_click`、`WindowedStudioApp` 单接收者分流与 `ExportAc/A2r` 收口。[AC-02]
- [x] T-04 / work（T-03）打通 `plan020_window_routing` 全部 4 项测试。[AC-02]
- [x] T-05 / work（T-04）复跑 `fmt --check`、`clippy -D warnings` 与 `forge-studio` 全回归。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查遮挡、Alt+Click 与失焦释放语义。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新计划索引/路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）复验 `main`、`wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-020/auto-forge`，分支 `codex/plan-forge-020-dev`，记录目录 `D:/autostack/plan-artifacts/plan-020/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-020 r1 · outcome: pass（规划静态检查）。
2026-12-13 · stage: review · PLAN-020 r1 · outcome: pass（`fmt --check`、`clippy -D warnings`、`forge-studio` `26/26` 全绿，`plan020_window_routing` `4/4` 通过，遮挡隔离/Alt+Click 拾取/失焦复位/Export 收口验证闭环，沉淀 `docs/specs/windowed-pointer-routing.md` 并归档合入 `main`）。

## 10. 待澄清事项

无阻断澄清项。
