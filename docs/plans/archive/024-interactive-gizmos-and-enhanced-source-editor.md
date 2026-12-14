---
plan_id: PLAN-024
status: done
feature_name: AutoForge Interactive Gizmos & Enhanced Source Editor · 2D/3D可视Gizmo拖拽与源码编辑器增强
author: [Codex]
created_at: 2026-12-14
updated_at: 2026-12-14
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-017, auto-forge/PLAN-020, auto-forge/PLAN-023]
supersedes_spec_components: []
new_spec_components: [docs/specs/interactive-gizmos-and-editor.md]
touched_goals: []
---

# PLAN-024 · Interactive 2D/3D Gizmos & Enhanced Source Editor

## 0. 变更摘要

2026-12-14 · Wave 3.6 第 1 步，r1。落实“2D/3D 画布直接拖拽 Gizmo + 源码编辑体验增强（语法高亮、行号栏、诊断一键 Ask AI 修复）”。

## 1. 目标

让创作者在 `Edit` 模式下直接在 2D/3D 视口抓握 X/Y/Z 轴手柄拖拽调整节点位置（松手事务写回 `.at` 并支持 `Undo`），同时在 `Workbench -> Files` 中获得 Auto `.at` 语法着色与诊断行号标记，并在编译出错时一键把诊断与源码发给 AI 修复。

## 2. 架构方案

1. `forge-project`: 增加 `EditKind::SetTuple3(String, String, String)`，支持原子修改 3D `(x, y, z)` 位置字面量并保留非拖拽轴 `.field` 绑定表达式。
2. `forge-studio::canvas2d` & `forge-runtime::view3d_gpu`:
   - 2D: 在选中实例中心绘制红/绿 X/Y 轴 Gizmo 与移动方块，`hit_test_gizmo_2d` / `apply_gizmo_2d_drag` 实现平滑预览，释放时事务提交 `SetTuple2`。
   - 3D: `View3dGpuSession` 在高亮节点 `world_center` 绘制 X/Y/Z 三色轴箭头，`hit_test_gizmo_3d` / `project_gizmo_drag_3d` / `set_instance_preview_offset` 实现实时 GPU 拖拽反馈，释放提交 `SetTuple3`。
3. `forge-studio::editor_highlight` & `workbench` / `studio_app`: Zero-dependency `AtSyntaxHighlighter` (`iced::advanced::text::Highlighter`) + 同步行号/错误标记边栏 + `diag-ai-fix-btn`（一键把诊断与缓冲源码组装为定向 AI 修复任务）。

## 3. 技术栈

`forge-project`, `forge-runtime`, `forge-studio`, `iced 0.14.2` (`text_editor::highlight_with`), `glam`, `agp::render3d`.

## 4. 详细设计

1. **2D & 3D Transform Gizmos**：只在 `InteractionMode::Edit` 显示与命中测试；拖拽期仅更新内存视觉偏移，不污染磁盘与历史栈；松手若位移非零再走 `EditIntent` + `Changeset` 提交。
2. **源码语法高亮与行号边栏**：支持 `node`/`widget`/`model`/`msg`/`on`/`view-2d`/`view-3d` 关键字、3D/2D 场景原语、字符串/反引号插值、数字、`.field` 成员与 `//` 注释高亮；左侧同步显示 `1..N` 行号，`>` 指示当前跳转行，`!` 指示诊断报错行。
3. **诊断一键 AI 修复 (`AskAiFixDiagnostics`)**：点击 `diag-ai-fix-btn` 将首个（及关联）诊断文件/行号/报错信息与当前 `editor_buffer` 组装成精准修复请求，复用后台 `submit_ai_request` 异步产生 `PendingAiProposal` 供审阅接受。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-GIZMOED-01 | add | `docs/specs/interactive-gizmos-and-editor.md` | 此前位置仅靠文本/Inspector数值改写，源码区无高亮/行号且报错需手动写Prompt → 规定 2D/3D Gizmo 拖拽事务提交契约、Auto 语法高亮行号与一键 AI 修复 | 补齐核心桌面可视直觉操作与代码编辑效率 | AC-01..AC-05 |

## 5. 测试设计

新增 `crates/forge-studio/tests/plan024_gizmos_and_editor.rs`：
- `v_2d_gizmo_drag_updates_source_and_undo`: 在 `Edit` 模式拖拽 2D X/Y 手柄，验证预览更新、松手提交写回 `src/main.at`、且 `Undo` 精确还原。
- `v_3d_gizmo_axis_drag_updates_source_and_undo`: 选中 3D 节点后测试 `hit_test_gizmo_3d` 与单轴拖拽，验证保留其余轴表达式、提交更新 `src/main.at` 及 3D 场景像素/中心更新，并验证 `Undo` 还原。
- `v_source_editor_syntax_highlight_and_line_gutter`: 验证 `AtSyntaxHighlighter` 正确识别关键字/字面量/注释/成员，且行号边栏正确标注诊断行 `!` 与焦点行 `>`。
- `v_diagnostics_one_click_ai_fix_repairs_broken_source`: 保存语法错源触发诊断后，点击 `diag-ai-fix-btn` 触发回放修复并 `Accept AI`，验证源码自动修正、诊断清空、live 产品恢复运行。

## 6. 验收标准与执行步骤

- [x] T-01 / work（前置）确认 `iced` 0.14.2 `Highlighter` 接口并冻结接口至 `t01-freeze.md`。
- [x] T-02 / work（T-01）实现 `EditKind::SetTuple3`、2D Canvas Gizmo 与 3D GPU Gizmo 命中/拖拽。
- [x] T-03 / work（T-02）实现 `editor_highlight.rs`、行号边栏与 `diag-ai-fix-btn`。
- [x] T-04 / work（T-03）编写并跑通 `plan024_gizmos_and_editor` `4/4` 测试。
- [x] T-05 / work（T-04）复跑 `fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 与 `forge-project`/`forge-runtime`/`forge-studio` 回归。
- [x] T-06 / review（T-05）独立复核拖拽期零磁盘污染与 `Play` 模式隐藏 Gizmo。
- [x] T-07 / merge（T-06）沉淀 `interactive-gizmos-and-editor.md`、更新台账并 `--no-ff` 合入 `main`。
- [x] T-08 / merge（T-07）`wt-guard.ps1` 清树并归档本计划。

## 7. 复审记录

2026-12-14 · stage: new · PLAN-024 r1 · outcome: pass（规划静态检查）。
2026-12-14 · stage: done · PLAN-024 r1 · outcome: pass（`fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 零禁用依赖、`plan024_gizmos_and_editor` `4/4`、`forge-project`/`forge-runtime`/`forge-studio` 全量回归通过；沉淀 `docs/specs/interactive-gizmos-and-editor.md`）。
