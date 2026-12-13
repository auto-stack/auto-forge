---
plan_id: PLAN-016
status: done
feature_name: AutoForge Interactive Authoring UI · 可输入 AI 对话栏、可编辑检查器与确认弹窗
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-015, auto-forge/PLAN-013]
supersedes_spec_components: []
new_spec_components: [docs/specs/desktop-interactive-authoring-ui.md]
touched_goals: []
---

# PLAN-016 · Interactive AI Bar, Editable Inspector & Scope Dialogs · 核心交互界面

## 0. 变更摘要

2026-12-13 · Wave 3，r1。当前仅完成草案编制与静态复核，实施、构建与运行验收均未开始。

## 1. 目标

把 `StudioOverlayUi` 从“只读状态展示条”升级为真正可用的桌面创作界面：在 `Create` / `Edit` 模式下支持 **底部可输入 AI Prompt 对话与 Diff 预览栏**、**右侧可编辑 Inspector 属性表单（含 `Undo`/`Redo` 与 `Ctrl+Z`/`Ctrl+Y`）**、**三级作用域确认弹窗**（对接 `ScopeCoordinator`）、以及 **`CreationSlot` 渐进创作引导卡**；切入 `Play` 模式时完整隐藏全部创作浮层，并将键盘与鼠标完全交给产物。

## 2. 架构方案

`StudioRuntime` 持有 `AgentOrchestrator`、`ProgressiveCoordinator`、AI 草稿状态与 Inspector 表单缓冲区 → `StudioOverlayUi` 渲染顶部工具栏 + 右侧可编辑 Inspector / CreationSlot 面板 + 底部 AI 对话/提案 Diff 条 + 居中作用域确认模态框 → 全部修改经 `ForgeAppSession` 事务预览/接受，不越权写盘。

## 3. 技术栈

Windows `x86_64`、`forge-studio`、`forge-app::{ForgeAppSession, ScopeCoordinator, ProgressiveCoordinator}`、`forge-agent::{AgentOrchestrator, ReplayProvider, RealHttpProvider}`、`iced` 0.14（`text_input`, `scrollable`, `button`, `container`）。

## 4. 需求分析与背景调查

依据 [交互模型](../design/interaction-model.md)、[PLAN-002](../plans/archive/002-agent-proposals-preview-and-observed-apply.md)、[PLAN-006](../plans/archive/006-progressive-creation.md) 与 [PLAN-013](../plans/archive/013-multifile-projects-scope-and-asset-workbench.md)。底层编辑、AI 提案预览、三级作用域与渐进槽位均已在 `forge-app` / `forge-agent` 完备，但 `PLAN-010` 交付的 `StudioOverlayUi` 只有顶部状态按钮，缺少文本输入框、属性编辑控件与确认模态框。

## 5. 详细设计

1. **可编辑 Inspector 与撤销快捷键（`crates/forge-studio/src/studio_app.rs`、`compositor.rs`）**：
   - 在选中对象后，为每个可编辑 `InspectorProperty` 绑定 `text_input` 草稿映射与 `Apply` 按钮，提交 `EditIntent::SetLiteral*` 并实时刷新 `ProductSurfaceUi` / `View3dGpuSession`。
   - 提供 `Undo` / `Redo` 按钮，并在非文本输入聚焦或修饰键按下时响应 `Ctrl+Z` / `Ctrl+Y`；若触发不兼容 Schema，自动弹出 `Confirm Reset` / `Cancel`。
2. **底部 AI 对话栏与提案 Diff 预览（`crates/forge-studio/src/studio_app.rs`）**：
   - 在 `Create`/`Edit` 底部展示 AI 输入框、`Preview` / `Cancel` 按钮，调用绑定的 `AgentPort` 提交并显示提案解释、受影响文件列表与行级前后对比；提供 `Accept` / `Reject` 按钮进入事务提交或清理候选。
3. **三级作用域确认弹窗与 `CreationSlot` 引导卡**：
   - 当作用域为集合（`ExplicitCollection`）或生成规则（`GeneratorRule`）且尚未确认时，显示模态框展示 `ScopeCoordinator` 计算的影响文件/条目摘要与 `Confirm` / `Fallback Single` / `Cancel` 按钮。
   - 若工程存在 `CreationSlot`，在检查器内显示激活/问答/暂缓（`Defer`）按钮与偏好记忆管理。
4. **`Play` 模式严格隔离**：
   - 进入 `Play` 时不渲染任何 AI 栏、检查器与模态框；全部键盘（如方向键/WASD/Space）与鼠标点击直接派发给产物（`Esc` 除外，用于退出 `Play`）。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-AUTHUI-01 | add | `docs/specs/desktop-interactive-authoring-ui.md` | 当前 `StudioOverlayUi` 仅含只读标签与按钮 → 规定桌面可编辑检查器、AI 对话 Diff 栏、三级作用域确认模态框及 `Play` 输入独占边界 | 将 `002`/`006`/`013` 创作语义完整产品化到桌面窗口 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan016_authoring_ui.rs`，执行 `cargo test -p forge-studio --test plan016_authoring_ui -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-UI-EDITABLE-INSPECTOR-UNDO` | 选中 Counter 控件，在 Inspector 输入新文本/步长并点击 Apply，随后触发 `Undo` / `Redo` | 源码、实时画面文本与 revision 同步变化，Undo/Redo 往返一致 |
| `V-UI-AI-BAR-PREVIEW-ACCEPT` | 使用本地 `ReplayProvider` 注入 AI Prompt 提交并展示 Diff 预览，先点击 `Reject` 再重新提交并 `Accept` | `Reject` 保持工程零改动；`Accept` 后候选生效且保留已有运行态 |
| `V-UI-SCOPE-CONFIRM-MODAL` | 触发多目标 `ExplicitCollection` 与 `GeneratorRule` AI 提案，验证确认弹窗弹出并点击确认 | 未确认前阻断修改并显示影响文件摘要，点击 `Confirm` 后顺利进入 `PreviewReady` 并应用 |
| `V-UI-PLAY-MODE-KEYBOARD-ISOLATION` | 打开带输入与创作浮层的工程并切入 `Play`，连续发送键盘/鼠标事件并验证画面及 `Esc` 返回 | `Play` 帧内创作浮层不可见，输入全部到达产物；按 `Esc` 恢复 `Create` 浮层 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `ForgeAppSession` AI 提案挂载点与 `StudioOverlayUi` 焦点/快捷键边界，冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 实现 AI 栏、可编辑 Inspector、作用域确认模态框、`CreationSlot` UI 并通过 4 项 `V-UI-*` |
| AC-03 / work | T-05 复跑 `fmt --check`、`clippy --workspace --all-targets --no-deps -- -D warnings` 与全工作区回归 |
| AC-04 / review | T-06 独立复核 `Play` 模式隐藏与快捷键不吞产物输入边界 |
| AC-05 / merge | T-07、T-08 沉淀 `desktop-interactive-authoring-ui.md`、更新文档并归档合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `AgentOrchestrator` 与 `ForgeAppSession` 交互状态耦合点，冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-studio/tests/plan016_authoring_ui.rs` 骨架。[AC-01]
- [x] T-03 / work（T-02）实现可编辑 Inspector 表单、`Ctrl+Z`/`Ctrl+Y` 与 `CreationSlot` 面板。[AC-02]
- [x] T-04 / work（T-03）实现底部 AI Prompt/Diff 预览栏、作用域确认弹窗与 `plan016_authoring_ui` 4 用例。[AC-02]
- [x] T-05 / work（T-04）复跑全工作区测试、`fmt --check` 与 `clippy` 零警告。[AC-03]
- [x] T-06 / review（T-05 停写）独立复审提案拒绝零副作用与 `Play` 模式隔离。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新计划索引与路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试、执行 `wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-016/auto-forge`，分支 `codex/plan-forge-016-dev`，记录目录 `D:/autostack/plan-artifacts/plan-016/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-016 r1 · outcome: pass（规划静态检查，未执行产品验证）。依赖 `PLAN-015` 与 `PLAN-013` 均明确。next: work，待 `PLAN-015` 合入后启动。
2026-12-13 · stage: merge · PLAN-016 r1 · outcome: pass（`84/84` 全工作区测试通过，`plan016_authoring_ui` 4/4 通过，`fmt --check` 与 `clippy -D warnings` 零警告；已沉淀 [desktop-interactive-authoring-ui.md](../../specs/desktop-interactive-authoring-ui.md) 并归档合入 `main`）。

## 10. 待澄清事项

T-01 须确认用户通过 `LauncherSettings` 启用 `RealHttpProvider` 与测试时注入 `ReplayProvider` 的无侵入切换钩子（仅限构造/测试入口注入，不修改正式生产鉴权路径）。
