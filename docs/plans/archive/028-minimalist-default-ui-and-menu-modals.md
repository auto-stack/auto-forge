---
plan_id: PLAN-028
status: done
feature_name: Minimalist Default Launcher & Menu-Driven Config Windows · 极简默认首屏与菜单配置弹窗
author: [Codex]
created_at: 2026-12-14
updated_at: 2026-12-14
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-026, auto-forge/PLAN-027]
supersedes_spec_components: []
new_spec_components: [docs/specs/minimalist-ui-and-menu-modals.md]
touched_goals: []
---

# PLAN-028 · Minimalist Default Launcher & Menu-Driven Config Windows

## 0. 变更摘要

2026-12-14 · Wave 3.8 起草 r1。收口 AutoForge 的默认呈现：复杂的配置单与工作台面板默认折叠退回菜单弹窗，确保默认首屏只有“三选一（App / 2D Game / 3D Game）+ 提示词输入框 + 创建”，进入工程后默认也仅保留极简顶栏、全宽实时产品画布与底部对话栏。

## 1. 目标与交互原则

1. **极简默认启动页**：
   - 居中英雄区只呈现标题、三选一分段切换（`App` / `2D Game` / `3D Game`）、单行大型提示词输入框与“创建”按钮（支持回车直接创建）。
   - 不在首屏常驻工程名输入框、空历史项目框、全宽本地文件夹输入框及常驻底部状态条；项目目录名缺省为空，未填写时自动从 Prompt 推导干净的 ASCII slug。
2. **所有复杂配置归入菜单弹窗**：
   - Launcher 顶栏右上角仅保留 `Projects` 与 `Settings` 菜单按钮，分别弹出居中配置窗（打开已有工程 / 最近工程列表、AutoUI 主题/明暗/可选工程名/本地模型参数）。
   - Studio 顶栏右侧精简为 `Tools`（左侧源码/层级/诊断/资产/记忆抽屉）、`Inspector`（右侧检查器，仅在 `Edit` 模式或点击菜单或选中有对象时显示）、`Export`（统一收纳 `.exe` 打包与 `Export AC`/`A2R`）、`Settings`（AutoUI 主题/明暗与默认 AI Scope）。
   - 支持 `Escape` 一键关闭当前打开的弹窗/配置窗口。

## 2. 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-MINUI-01 | add | `docs/specs/minimalist-ui-and-menu-modals.md` | 此前 Launcher/Studio 常驻工程名、空最近列表、常驻 Inspector 与独立多导出/主题按钮 → 默认极简聚焦主输入与产品画布，全部配置窗口与高级工具通过顶部菜单弹窗/抽屉按需打开 | 对齐 `interaction-model.md` 首屏直觉体验并保留全部专业创作能力 | AC-01..AC-05 |

## 3. 验收标准与执行步骤

- [x] T-01 / work（前置）锁定 `PLAN-028` 至独立三仓 worktree `D:\autostack\.wt\forge-028`，保持 `auto-lang` / `auto-ui` 只读。
- [x] T-02 / work（T-01）重构 `launcher.rs` 与 `compositor.rs`：实现极简居中三选一 + Prompt 首屏、Prompt 自动生成 slug、`Projects` / `Settings` 居中菜单弹窗与 `Escape` 关闭。
- [x] T-03 / work（T-02）重构 `studio_app.rs`：精简默认顶栏与底部 AI 栏、默认隐藏右侧 Inspector（`Edit`/选中/菜单按需开启）、将 `Export AC`/`A2R` 并入 Export 菜单窗、新增 Studio `Settings` 弹窗。
- [x] T-04 / work（T-02, T-03）更新既有默认布局断言（`plan020_window_routing`、`plan026_real_e2e_polish`）并新增 `plan028_minimal_ui.rs` 覆盖首屏极简性与菜单弹窗交互。
- [x] T-05 / review（T-04）跑通 `fmt --check`、`clippy -D warnings` 与全套 `forge-studio` 回归测试，并抓取、目检 5 张极简首屏与菜单弹窗真机截图。
- [x] T-06 / merge（T-05）沉淀 `docs/specs/minimalist-ui-and-menu-modals.md`（`SD-MINUI-01`），更新台账/路线图并 `--no-ff` 合入 `main`。
- [x] T-07 / merge（T-06）`wt-guard.ps1` 清树、归档 `PLAN-028` 并在游离 `main` worktree 上完成干净复验。

## 4. 复审记录

- 2026-12-14 · stage: new · PLAN-028 r1 · outcome: pass（起草完成并进入实施）。
- 2026-12-14 · stage: closeout · PLAN-028 r1 · outcome: pass
  - 清单核验：`T-01`..`T-07` 全部完成，Launcher 与 Studio 默认界面均保持极简，所有低频配置与导出功能均可通过顶部菜单与快捷键 `Escape` 呼出/关闭。
  - 静态与测试验证：`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 及 `plan015`/`plan016`/`plan018`/`plan019`/`plan020`/`plan021`/`plan026`/`plan027`/`plan028` 共 30 个测试全绿；5 张真实渲染截图（默认极简首屏、Launcher Settings/Projects 弹窗、默认极简 Studio、Studio Settings 弹窗）逐张目检通过。
  - 规范沉淀：`docs/specs/minimalist-ui-and-menu-modals.md`（`SD-MINUI-01`）。
