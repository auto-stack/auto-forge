---
plan_id: PLAN-038
status: completed
feature_name: Windows UX Polish, CJK Hardening & Real Acceptance · Windows 边界体验收官、中文加固与综合验收
author: [Antigravity]
created_at: 2026-12-16
updated_at: 2026-12-16
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-036, auto-forge/PLAN-037]
supersedes_spec_components: []
new_spec_components: [docs/specs/windows-e2e-ux-acceptance.md]
touched_goals: []
---

# PLAN-038 · Windows UX Polish, CJK Hardening & Real Acceptance

## 0. 变更摘要

2026-12-16 · Wave 4.5 收官计划（r1）。对前序真实成品实战暴露的所有 Windows 用户交互与边界细节做系统级清零打磨：替换 Launcher Trial 原始调试摘要、补齐模型断网/缺 Key 引导、加固 Windows 中文 CJK 字体与中文/空格路径全链路、统一全局快捷键与多分辨率自适应布局，并完成双实战成品的综合验收与人工截图核验。

## 1. 验收标准与执行步骤

- [x] T-01 / work Launcher 与 Trial 交互打磨：移除 `launcher.rs` Trial 卡片原始 `states={...}` 调试串，改为人性化中文/英文摘要（标题、核心交互提示、主题）与一键进入 Studio；补全模型超时、断网或 API Key 缺失时的清晰行内引导与保留 Prompt 一键重试。
- [x] T-02 / work Windows 中文 CJK 字体、输入与路径边界加固：核查 Iced 在 Studio、Launcher 及 `forge-player` 渲染中文标题/任务/提示词时无方框缺字；验证含中文及空格字符的工程目录和导出输出目录在保存、AI 提案、TileMap/AppData 读写及冷启动 `.exe` 运行全链路无乱码或转义错误。
- [x] T-03 / work Studio 全局快捷键与多分辨率响应收口：统一 `Ctrl+S`（保存）、`Ctrl+Z`/`Ctrl+Y`（撤销/重做）、`F5`（Play/Stop）、`F3`（Debug 叠层）、`Escape`（关闭弹窗或取消拖拽）；在 `1024x700`、`1280x800`、`1600x960` 分辨率下核查顶栏、菜单弹窗与视图无遮挡/截断；导出弹窗增加“打开输出目录”与导出自检状态显示。
- [x] T-04 / review 编写并跑通 Windows 体验收官综合验收测试 `crates/forge-studio/tests/plan038_windows_acceptance.rs`（串联「TorchKeep」与「FocusFlow」双实战成品、中文路径/CJK 截图、多分辨率压测及 `cargo tree -p forge-player --depth 1` 零禁用依赖审计）。
- [x] T-05 / review 人工逐张检视 `D:\autostack\plan-artifacts\plan-038\auto-forge\screenshots\` 全部端到端截图并清零发现的视觉与交互缺陷。
- [x] T-06 / merge 沉淀 `docs/specs/windows-e2e-ux-acceptance.md`（`SD-WINUX-01`）并更新路线图状态，提交并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清理工作树、归档计划并在隔离 `main` 工作树干净复验，完成 Wave 4.5 Windows 体验收官。

## 2. 复审记录

- 2026-12-16 · stage: new · PLAN-038 r1 · outcome: pass（起草完成，待核准执行）。
- 2026-12-16 · stage: close · PLAN-038 r1 · outcome: pass（`T-01`–`T-07` 全项完成并独立复审通过：`fmt`/`clippy -D warnings` 0 警告、`forge-player` 零禁用依赖、`forge-runtime` 14/14、`plan028` 3/3、`plan034` 2/2、`plan035` 4/4、`plan036` 2/2、`plan037` 2/2、`plan038` 2/2，5 张端到端截图人工检视通过，已沉淀 `SD-WINUX-01` 并归档）。
