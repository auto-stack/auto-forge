---
plan_id: PLAN-021
status: done
feature_name: AutoForge Async Jobs & Launcher Flow · 异步后台任务流与启动页完整工作流
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-015, auto-forge/PLAN-020]
supersedes_spec_components: []
new_spec_components: [docs/specs/async-jobs-and-launcher-workflow.md]
touched_goals: []
---

# PLAN-021 · Async Background Jobs & Launcher Trial Workflow · 异步后台任务流与启动页完整工作流

## 0. 变更摘要

2026-12-13 · Wave 3.5，r1。消除 LLM 提案、原型创建与独立 `.exe` 打包对桌面 UI 主线程的同步阻塞，同时补齐 Launcher「打开任意已有工程」与「新建原型先试玩再接受/丢弃」流程。

## 1. 目标

让桌面端在真实 LLM 请求、原型生成或 `ac.mod/a2r.mod` 编译期间始终保持窗口流畅刷新（实时显示进度阶段且可真取消），并在启动页提供完整的已有工程打开入口及隔离区试玩确认体验。

## 2. 架构方案

`crates/forge-studio/src/jobs.rs`（8 MB 栈后台 Worker 线程 + `mpsc` 通道进度/结果队列 + 共享 `CancelToken`）↔ `StudioShell` / `StudioRuntime`（`poll_background_jobs()` 在每帧渲染与测试轮询中非阻塞消费事件）↔ `LauncherSurfaceUi`（新增 `open_project_path` 输入框、打开工程命令、隔离 Staging 原型试用状态 `PendingTrial` → 接受/重试/取消）。

## 3. 技术栈

Windows `x86_64`、`std::thread` + `std::sync::mpsc`、`forge-agent` (`CancelToken`, `StreamEvent`)、`forge-app` (`PrototypeCoordinator`, `ForgeAppSession`)、`forge-outputs`、`forge-studio`。

## 4. 需求分析与背景调查

依据 [产品愿景](../design/product-vision.md)、[交互模型](../design/interaction-model.md#L5-L10) 与 [架构 §5](../design/architecture.md#L35-L41)。此前 `submit_agent_prompt`、`create_prototype_from_launcher` 与 `ExportModalState::build_bundle` 都在主事件循环内同步阻塞执行，导致界面冻结且等待中无法触发 `CancelToken`；且 Launcher 只有最近工程列表而无显式目录打开入口与创建前试玩态。

## 5. 详细设计

1. **后台任务调度器（`crates/forge-studio/src/jobs.rs`）**：
   - 支持三类后台长任务：`AiProposal`、`CreatePrototypeTrial`、`BuildStandaloneBundle`。
   - 实时向 UI 发送 `JobProgress { stage, stream_chars, preview_text }`、`JobCompleted`、`JobCancelled`、`JobFailed`；点击 `Cancel` 真正触发 `CancelToken::cancel()`，拒绝迟到/过时版本结果并保留原已接受工程状态。
2. **Launcher 打开已有工程与试玩再接受（`crates/forge-studio/src/launcher.rs`, `compositor.rs`）**：
   - 新增 `launcher-open-path` 输入框与 `launcher-open-btn` 打开按钮，支持校验并打开磁盘上任意合法 AutoForge 工程并写入 `RecentProjectsStore`。
   - 新建原型默认进入轻量隔离试玩预览状态（展示生成标题、主题、首个可交互动作试玩），用户点击 **Accept & Create Project** 才正式落盘打开，或点击 **Discard / Retry Prompt** 无残留删除临时区并保留用户输入类型与 Prompt。
3. **测试可控性**：
   - 提供 `wait_active_jobs_for_test(timeout)` 供无头测试与异步慢速 Mock Provider（模拟分片流式响应 + 取消信号）确定性断言，不破坏已有同步接口兼容。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-ASYNCJOBS-01 | add | `docs/specs/async-jobs-and-launcher-workflow.md` | 当前 AI/创建/打包同步阻塞主线程且 Launcher 缺任意工程打开与试玩确认 → 规定 8 MB 后台 Worker、实时取消、打开已有工程与隔离试玩确认语义 | 保证桌面 UI 零假死与完整首屏体验 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan021_async_launcher.rs`，执行 `cargo test -p forge-studio --test plan021_async_launcher -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `v_async_ai_progress_and_cancel` | 注入慢速分片 AgentPort，提交 AI 请求并在收到阶段进展时点击 `ai-cancel-btn` | UI 主线程不阻塞、显示阶段进展；取消后不应用任何补丁且工程修订号不变 |
| `v_async_bundle_export_progress` | 通过 `studio-export-modal` 异步启动打包任务并轮询完成 | 构建过程中 UI 状态实时更新，完成后精准产出可用 `.exe` |
| `v_launcher_open_arbitrary_project` | 在 Launcher 输入非最近列表工程路径并点击打开 | 成功加载并切换至对应 Workspace 且写入 recents；非法路径展示内联错误不崩溃 |
| `v_launcher_trial_discard_and_accept` | Launcher 创建原型进入试玩态后分别验证丢弃保留草稿与正式接受建工程 | 丢弃零文件残留且保留 Prompt 与选型；接受后正式落盘进入可交互 Workspace |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `ForgeAppSession` / `AgentPort` 跨线程安全边界（`Send` 边界仅传输入快照与结果）并冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 实现 `jobs.rs`、Launcher 打开/试玩确认与 4 项验证用例 |
| AC-03 / work | T-05 复跑 `fmt --check`、`clippy -D warnings` 与全工作区回归 |
| AC-04 / review | T-06 独立复核取消语义、迟到响应丢弃与丢弃试玩零残留 |
| AC-05 / merge | T-07、T-08 沉淀 `async-jobs-and-launcher-workflow.md`、更新台账并 `--no-ff` 合入 `main` |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `AgentPort`/`PrototypeCoordinator`/`build_standalone_bundle` 线程边界并冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-studio/tests/plan021_async_launcher.rs` 骨架。[AC-01]
- [x] T-03 / work（T-02）实现 `crates/forge-studio/src/jobs.rs` 与 AI/打包异步管线及 `CancelToken`  Wiring。[AC-02]
- [x] T-04 / work（T-03）实现 Launcher 打开工程入口、试玩确认工作流并打通全部 4 项测试。[AC-02]
- [x] T-05 / work（T-04）复跑 `fmt --check`、`clippy -D warnings` 与全工作区回归。[AC-03]
- [x] T-06 / review（T-05 停写）独立复审取消竞态与试玩回退清洁度。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新台账/路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）复验 `main`、`wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-021/auto-forge`，分支 `codex/plan-forge-021-dev`，记录目录 `D:/autostack/plan-artifacts/plan-021/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-021 r1 · outcome: pass（规划静态检查）。
2026-12-13 · stage: review · PLAN-021 r1 · outcome: pass（`fmt --check`、`clippy -D warnings`、`forge-studio` 全量及 `plan021_async_launcher` `4/4`、`forge-agent`/`forge-app`/`forge-runtime`/`forge-project` 全绿，验证非阻塞流式进展、`CancelToken` 真取消、过期修订丢弃、Launcher 打开任意工程与试玩零写入回退/正式接受，沉淀 `docs/specs/async-jobs-and-launcher-workflow.md` 并归档合入 `main`）。

## 10. 待澄清事项

注意 `TopdownAvSession` 与 `ForgeProject` 含 `!Send` 成员（`Rc`），后台线程只能接收独立 `ContextSnapshot`/克隆文件映射/授权参数并在完成后返回纯数据 `Proposal` / `StandaloneBundleManifest`，由主线程校验修订号后统一应用。
