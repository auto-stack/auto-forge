---
plan_id: PLAN-009
status: completed
feature_name: AutoForge Unified Live Session · 底座合流、热更新与导出接线
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-001, auto-forge/PLAN-004, auto-forge/PLAN-007, auto-forge/PLAN-008]
supersedes_spec_components: []
new_spec_components: [docs/specs/unified-live-session-and-export-wiring.md]
touched_goals: []
---

# PLAN-009 · Unified Live Session · 底座合流、热更新与导出接线

## 0. 变更摘要

2026-12-13 · Wave 2 首份计划，r1。当前仅完成草案编制与静态复核，实施、构建和运行验收均未开始。

## 1. 目标

把第一波中分别独立交付的 `LiveEditSession`（008）、`World3dSession`（007）与 `forge-outputs`（004）合流进统一应用主会话 `ForgeAppSession`（[session.rs](../../crates/forge-app/src/session.rs)）和 Studio Shell（[app.at](../../apps/forge/src/front/app.at)），消除“各 crate 仅独立通过、主会话未闭环”的孤岛状态。

## 2. 架构方案

Studio UI (`apps/forge/src/front/app.at`) → `ForgeAppSession`（统一模式分派、预览、热更新、3D 拾取、导出门禁）→ `forge-runtime::{PreviewSession, LiveEditSession, World3dSession}` / `forge-outputs::{build_ac_output, build_a2r_output}`。依赖拓扑为 `forge-app -> {forge-project, forge-runtime, forge-agent, forge-outputs}`，无环依赖。

## 3. 技术栈

Rust 2021 工作区、ACE AV、AGE `agp::render3d::raycast`、`forge-outputs`（`ac.mod/1` 与 `rustc cdylib`）。仅使用已有工作区与兄弟仓接口，不新增平行运行时或编译器。

## 4. 需求分析与背景调查

依据 [V2 架构 §3–6](../design/architecture.md)、[路线图第二波](../strategy/roadmap.md#第二波wave-2--009014建议路线与执行顺序)。第一波审计发现：`ForgeAppSession::accept_preview()` 仍走 `restart_live_session()` 全重启，未能消费 `LiveEditSession` 的原生 `open_session` 状态保留与不兼容确认分支；`ForgeAppSession` 尚未直接挂载 `World3dSession` 或调用 `forge-outputs` 进行发布门禁诊断。

## 5. 详细设计

1. **`crates/forge-app/Cargo.toml`**：新增 `forge-outputs = { path = "../forge-outputs" }`，注册 `[[test]] name = "plan009_unified" path = "tests/plan009_unified.rs"`。
2. **`apps/forge/src/front/app.at`**：新增主会话状态与消息：
   - 热更新确认：`ConfirmReset`、`CancelReset`、`needs_reset_confirm`、`reset_scope_text`
   - 视口类型：`active_scene_kind`（`"widget" | "scene2d" | "world3d"`）
   - 导出入口：`ExportAc`、`ExportA2r`、`export_status`
3. **`ForgeAppSession` 统一合流（`crates/forge-app/src/session.rs`）**：
   - 维护可选 `LiveEditSession`（仅对 Widget 工程启用，使用 `PreservationAllowlist::default_app_and_game()` 与共享 `self.registry`）及可选 `World3dSession`；在 `close()` / `Drop` 时确定性清理全部会话与资源引用。
   - 新增 `accept_preview_live(&mut self, fault: Option<PublishFault>) -> Result<LiveAcceptOutcome, ForgeAppError>`：兼容更新保留运行态不重启；遇到不兼容 Schema 变更返回 `NeedsResetConfirmation` 并同步 Studio 状态，由用户调用 `confirm_incompatible_reset(...)` 显式重启或拒绝保留旧版。
   - 新增 `undo_live(&mut self)`：结合 `LiveEditSession::undo_preserving_live_state` 在回退源码外观时保留活输入状态。
   - 新增 `export_product(&self, backend, out_dir, ac_text_lib, grants)`：从当前 `ForgeProject` 导出隔离 `forge.source-package/1` 并调用 `build_ac_output` / `build_a2r_output`，将未绑定 `CreationSlot` 或构建错误原样返回而不污染已有 `last-good` 产物。
   - 新增 `attach_world3d(&mut self, tracker)`、`pick_world3d(...)` 与 3D 视口模式门控（Play 禁编辑，Create/Edit 走统一 `AppDispatcher`）。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-UNIFY-01 | add | `docs/specs/unified-live-session-and-export-wiring.md` | 当前 001/004/007/008 接口孤立 → 由 `ForgeAppSession` 统一提供兼容热更新、重置门控、3D 会话联动与 `forge-outputs` 导出入口 | 消除库间断层，为桌面端 010 提供单一权威协调层 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-app/tests/plan009_unified.rs`，执行 `cargo test -p forge-app --test plan009_unified -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-UNIFY-LIVE` | 打开带 `input_text` 与 `color` 的工程，输入 `"甲"` → 发起改色预览 → 预览期间追加 `"乙"` → `accept_preview_live` → `undo_live` | 不走全重启，`input_text == "甲乙"` 与新颜色同时生效，撤销后恢复颜色且 `"甲乙"` 保留，`OwnerRegistry` 无泄漏 |
| `V-UNIFY-RESET` | 修改 `player_x` 类型 `int -> str` 并调用 `accept_preview_live`；先拒绝后再调用 `confirm_incompatible_reset` | 首次返回 `NeedsResetConfirmation` 且保留旧活会话可交互；确认后执行显式 Stop/Run 生效新版本 |
| `V-UNIFY-EXPORT` | 先导出未绑定 `EnterGame` 工程被门禁定位拒绝，再导出绑定后的有效工程至 AC/A2R 冷目录并运行冷 runner | 门禁阻断并返回精确 `UnboundCreationSlot` 诊断；合法导出生成干净可运行 AC/A2R 产物，不破坏 `last-good` |
| `V-UNIFY-WORLD3D` | `ForgeAppSession` 挂载 `World3dSession`，在 Edit/Play 模式切换后执行 3D 拾取与缩放更新 | Play 模式拒绝编辑；Create/Edit 拾取返回准确 `SourceKey`；`close()` 后视口与资产计数归零 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `Cargo.toml` 无环依赖与四方接口，T-02 建立 `plan009_unified.rs` |
| AC-02 / work | T-03、T-04 实现 `ForgeAppSession` 合流与 `app.at` 接线，`v_unify_live`、`v_unify_reset`、`v_unify_export`、`v_unify_world3d` 全绿 |
| AC-03 / work | T-05 复跑全工作区测试、`fmt --check` 与 `clippy --workspace --all-targets --no-deps -- -D warnings` 零警告 |
| AC-04 / review | T-06 在冻结提交上逐项独立复审，确认无绕行或残留旧路径 |
| AC-05 / merge | T-07、T-08 沉淀 `docs/specs/unified-live-session-and-export-wiring.md`，归档计划，`--no-ff` 合入并经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `forge-app -> forge-outputs` 依赖无环并冻结接口签名至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）在 `crates/forge-app/Cargo.toml` 接入依赖并创建 `tests/plan009_unified.rs`。[AC-01]
- [x] T-03 / work（T-02）更新 `apps/forge/src/front/app.at` 并实现 `ForgeAppSession` 的 `LiveEditSession` 热更新与重置门控接线。[AC-02]
- [x] T-04 / work（T-03）在 `ForgeAppSession` 接入 `World3dSession` 联动与 `export_product` 门禁导出。[AC-02]
- [x] T-05 / work（T-04）通过 `plan009_unified` 4 用例并复跑 `fmt`、`clippy` 与全工作区回归。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查所有 V 用例、错误隔离与 `OwnerRegistry` 计数归零。[AC-04]
- [x] T-07 / merge（T-06 通过）撰写 Spec、更新文档并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试、运行 `wt-guard.ps1` 清理工作树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-009/auto-forge`，分支 `codex/plan-forge-009-dev`，记录目录 `D:/autostack/plan-artifacts/plan-009/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: closeout · PLAN-009 r1 · outcome: pass。`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与全工作区 `53/53` 集成测试全部通过；Spec [unified-live-session-and-export-wiring.md](../../specs/unified-live-session-and-export-wiring.md) 已沉淀。

## 10. 待澄清事项

若 Widget 工程字段变更涉及 `LiveEditSession` 与 `PreviewSession` 双会话状态同步，T-01 须明确以 `LiveEditSession` 为权威活会话并在兼容提交后按需同步观察快照，不得出现双份运行源。
