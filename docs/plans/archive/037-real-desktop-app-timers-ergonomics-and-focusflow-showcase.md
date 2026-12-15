---
plan_id: PLAN-037
status: completed
feature_name: Real Desktop App Timers, Ergonomics & FocusFlow Showcase · 实用桌面 App 计时器/检索手感与 FocusFlow 实战
author: [Antigravity]
created_at: 2026-12-16
updated_at: 2026-12-16
plan_revision: 1
current_step: 7
total_steps: 7
depends_on: [auto-forge/PLAN-034, auto-forge/PLAN-035]
supersedes_spec_components: []
new_spec_components: [docs/specs/desktop-app-timers-and-showcase.md]
touched_goals: []
---

# PLAN-037 · Real Desktop App Timers, Ergonomics & FocusFlow Showcase

## 0. 变更摘要

2026-12-16 · Wave 4.5 第三计划（r1）。在 `PLAN-034` 的动态列表、多页路由与 `app_data.json` 持久化基础上，补齐实用桌面工具必需的实时计时器（番茄钟/倒计时）、回车直接提交、关键词即时搜索、标签切换及独立打包元数据继承，并通过实战打造实用桌面 App「FocusFlow（番茄钟 + 待办工作台）」完成冷启动与跨重启持久化验证。

## 1. 验收标准与执行步骤

- [x] T-01 / work 扩展 `crates/forge-runtime/src/app_data.rs`：新增倒计时与番茄钟状态（`@timer:start:<id>:<secs>`、`@timer:pause:<id>`、`@timer:reset:<id>`、`tick_timers(dt)`、`#{timer.<id>.mmss}`、`#{timer.<id>.ratio}`、结束时触发完成计数自增），以及 `@kv:inc:<key>:<delta>`、`@list:add:<list>:<input>:<tag_kv>`、`@list:cycle_tag:<list>:<id>` 与关键词搜索过滤（`search`）。
- [x] T-02 / work 在 `forge-studio`（`ProductSurfaceUi` / `studio_app.rs`）与 `forge-player`（`runtime_ui.rs` / `main.rs`）统一接入实时 Timer tick 驱动、`input` 回车提交（`on_submit`）、搜索栏即时过滤、标签选择切换与番茄钟结束音效提示。
- [x] T-03 / work 优化独立 App 打包导出（`forge-outputs/src/bundle.rs` / `forge-player`）：自动继承应用窗口标题、AutoUI 主题、图标资源与工程种子 `app_data.json`，确保独立冷跑时的自适应排版、重启持久化与零禁用依赖。
- [x] T-04 / work 端到端实战打造「FocusFlow（番茄钟 + 待办工作台）」实用桌面 App：一句话 Prompt 生成 → 在 Studio 切换 AutoUI 主题、使用 AI Bar 增量添加专注统计卡片与标签筛选 → 导出独立 `focusflow.exe` → 冷启动实机运行倒计时、增删搜改任务并二次重启核验持久化与截图。
- [x] T-05 / review 编写并跑通 `crates/forge-studio/tests/plan037_focusflow_app_showcase.rs`（覆盖 Studio 交互、AI 增量迭代、独立 `focusflow.exe` 冷启动及二次重启持久化截图核验）。
- [x] T-06 / merge 沉淀 `docs/specs/desktop-app-timers-and-showcase.md`（`SD-APPFLOW-01`），提交并 `--no-ff` 合入 `main`。
- [x] T-07 / merge 清理工作树、归档计划并在隔离 `main` 工作树干净复验。

## 2. 复审记录

- 2026-12-16 · stage: new · PLAN-037 r1 · outcome: pass（起草完成，待核准执行）。
- 2026-12-16 · stage: closeout · PLAN-037 r1 · outcome: pass（`fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 零禁用依赖、`forge-runtime` 14/14、`plan028` 3/3、`plan034` 2/2、`plan035` 4/4、`plan036` 2/2、`plan037` 2/2 全绿；4 张 Studio/Player 实机截图经 `read_file` 人工审阅；沉淀 `SD-APPFLOW-01`，归档并合入 `main`）。
