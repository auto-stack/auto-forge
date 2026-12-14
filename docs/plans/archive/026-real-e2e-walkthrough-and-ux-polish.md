---
plan_id: PLAN-026
status: done
feature_name: AutoForge Real-Machine E2E Walkthrough & UX Polish · 真机全流程端到端体验走查与界面手感打磨
author: [Codex]
created_at: 2026-12-14
updated_at: 2026-12-14
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-024, auto-forge/PLAN-025]
supersedes_spec_components: []
new_spec_components: [docs/specs/real-e2e-baseline.md]
touched_goals: []
---

# PLAN-026 · Real-Machine E2E Walkthrough & UI/UX Polish

## 0. 变更摘要

2026-12-14 · Wave 3.6 第 3 步，r1。对真实构建的 `auto-forge.exe` 与 `forge-player.exe` 执行端到端（Launcher → App / 2D 精灵与 Gizmo / 3D GLB 与 Gizmo → 导出并冷跑独立 `.exe`）完整实机走查与逐帧截图视觉评审，现场发现并修复界面重叠、可读性、快捷键与 AI 错误恢复体验痛点。

## 1. 目标

避免“单测全绿但真机一看布局挤占、字太暗或快捷键失灵”的盲区：真实跑通二进制并人工看图评审每一块界面，修掉实际交互和布局毛刺后固化为自动化基线测试。

## 2. 详细执行内容

1. **真实二进制构建与端到端实测走查**：
   - 构建 `auto-forge.exe` 与 `forge-player.exe`，对 Launcher、App（含源码高亮/行号/Diagnostics）、2D（含 PNG 精灵/Edit Gizmo/Hierarchy）及 3D（含 PBR GLB/RGB 3D Gizmo/Inspector）全场景抓取实际渲染截图保存至 `plan-artifacts/plan-026/auto-forge/screenshots/`。
   - 对导出生成的 App / 2D / 3D 独立 `.exe` 目录分别执行 `--smoke-frames` 截图与 `--verify` 检验。
2. **逐图视觉评审与针对性打磨**：
   - 使用视觉阅读直接检视全部 7 张实拍截图，重点核查：
     - Left Workbench 抽屉宽度与 5 标签页按钮/输入控件是否遮挡、换行挤压或文字截断；
     - 语法高亮、行号栏、Gizmo 颜色对比度与整体暗色面板清晰度；
     - 窗口内高频快捷键（`Ctrl+S` 保存源码、`Ctrl+Z`/`Ctrl+Y` 撤销/重做、`Escape` 关闭弹窗）；
     - AI 提供方缺失或编译报错时的友好提示与 Prompt 保留/重试体验。
   - 修复发现的所有 UI/布局/快捷键/Prompt 缺陷并重新抓图二次目检确认。
3. **固化基线回归**：
   - 新增 `crates/forge-studio/tests/plan026_real_e2e_polish.rs` 覆盖真二进制 CLI E2E 闭环、`Ctrl+S`/`Ctrl+Z` 快捷键、主要 HUD 控件非零不重叠边界校验、以及 AI 异常恢复保留 Prompt。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-REALE2E-01 | add | `docs/specs/real-e2e-baseline.md` | 此前缺少跨 App/2D/3D 真二进制截图走查与全局快捷键/控件防重叠基线 → 固化实机 E2E 视觉基线、`Ctrl+S`/`Esc` 快捷键与 AI 异常恢复不丢稿规则 | 确保交付窗口日常手感与视觉品质可靠 | AC-01..AC-05 |

## 3. 验收标准与执行步骤

- [x] T-01 / work（前置）构建 `auto-forge.exe` / `forge-player.exe` 并发起全场景真实渲染与导出走查，冻结发现清单至 `t01-freeze.md`。
- [x] T-02 / work（T-01）抓取全套 7 张真实 Studio & Standalone Player PNG 截图并逐张视觉检视，记录问题列表。
- [x] T-03 / work（T-02）修复视觉/布局/快捷键（`Ctrl+S`/`Esc`）/AI 错误恢复痛点并重截目检确认。
- [x] T-04 / work（T-03）编写并跑通 `plan026_real_e2e_polish.rs`（`3/3`）。
- [x] T-05 / work（T-04）复跑 `fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 与全工作区回归。
- [x] T-06 / review（T-05）独立核查截图与导出孤立性。
- [x] T-07 / merge（T-06）沉淀 `real-e2e-baseline.md`、更新台账/路线图并 `--no-ff` 合入 `main`。
- [x] T-08 / merge（T-07）`wt-guard.ps1` 清树并归档本计划。

## 4. 复审记录

2026-12-14 · stage: new · PLAN-026 r1 · outcome: pass（规划静态检查）。
2026-12-14 · stage: closeout · PLAN-026 r1 · outcome: pass（真机 7 张截图逐帧目检与修复后二次核查通过，`plan026_real_e2e_polish` 3/3、`plan024_gizmos_and_editor` 4/4、`plan025_gltf_3d_assets` 2/2、`fmt --check`、`clippy -D warnings` 与 `forge-player` 零禁用依赖全部通过）。
