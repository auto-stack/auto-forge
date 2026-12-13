---
plan_id: PLAN-013
status: completed
feature_name: AutoForge Multi-File & Workbench · 多文件重绑定、三级作用域与资产工作台
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-010]
supersedes_spec_components: []
new_spec_components: [docs/specs/multifile-scope-and-assets.md]
touched_goals: []
---

# PLAN-013 · Multi-File & Workbench · 多文件重绑定、三级作用域与资产工作台

## 0. 变更摘要

2026-12-13 · Wave 2 新计划，r1。当前仅完成草案编制与静态复核，实施、构建和运行验收均未开始。

## 1. 目标

补齐真实创作工作流中除单文件编辑外的三块结构性能力：**多 `.at` 文件跨模块引用与符号重命名**、**交互模型 §4 的三级修改作用域确认（单实例 / 集合批次 / 生成规则）**，以及**图形化授权资产导入与替换工作台（PNG / Mesh JSON / 音频）**。

## 2. 架构方案

`forge-project::refactor`（跨文件符号索引与多文件原子变更集）+ `forge-agent::{TargetScope::GeneratorRule, policy}`（三级作用域门禁）+ `forge-app::{scope, assets}`（作用域预览计算与许可资产工作台，替换时复用 008 `AssetGenerationManager`）。全部更改仍以普通 `.at` 源与受授权 `assets/` 为唯一真相。

## 3. 技术栈

Rust 2021 工作区、`ace-core` 语法与包编译、`sha2` 内容摘要、`forge-project` 事务日志、`forge-runtime::live::AssetGenerationManager`。

## 4. 需求分析与背景调查

依据 [交互模型 §4](../design/interaction-model.md#4-选中后修改)（“这棵树” vs “这一带的树” vs “今后生成的树”）、[架构 §3–4](../design/architecture.md#3-模块与公共协议)、[路线图 013](../strategy/roadmap.md)。当前 `TargetScope` 已有 `SingleInstance` 与 `ExplicitCollection`，缺少面向“今后生成的树”的 `GeneratorRule` 一级协议及影响清单预览；多文件重命名和图形化资产许可导入也仅有底层骨架。

## 5. 详细设计

1. **多文件工程与跨文件重命名（`crates/forge-project/src/refactor.rs`）**：
   - 构建多文件 `SourceIndex` 引用图（例如 `src/main.at` 引用 `src/scenes/village.at` 或 `src/ui/hud.at` 中的符号与 `CreationSlot`）。
   - `plan_cross_file_rename` 生成跨多文件的 `Changeset`，通过 `apply_changeset` 事务提交并在外部修改或 `PublishFault` 时原子回滚与撤销。
2. **三级作用域协议与确认门槛（`crates/forge-agent` & `crates/forge-app/src/scope.rs`）**：
   - 扩展 `TargetScope::GeneratorRule { rule_key: SourceKey, affected_summary: String, confirmed: bool }`；
   - `ProposalPolicy` 对未确认（`confirmed: false`）的 `ExplicitCollection` 与 `GeneratorRule` 返回 `ClarificationRequired`，对模糊或无法定位的作用域（如未指定实例集或无规则源位置）明确拒绝并回退提示单实例操作；
   - `ScopeCoordinator` 提前计算并向用户展示受影响文件、实例列表与未来生成行为差异摘要。
3. **授权资产工作台（`crates/forge-app/src/assets.rs`）**：
   - 支持导入/列出/校验/热替换 `assets/*.png`、`assets/*.mesh.json`、`assets/*.ogg|.wav`（按魔数头与 SHA-256 校验，禁止路径逃逸、symlink逃逸与空许可导入）；
   - 通过 `forge-project::Changeset` 落盘并在活跃会话中经 `AssetGenerationManager` 完成安全代次替换，支持撤销恢复旧资产引用。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-MULTI-01 | add | `docs/specs/multifile-scope-and-assets.md` | 当前仅测单文件/单实例与静态资产 → 支持多文件符号重命名、单实例/集合/规则三级作用域确认，以及带许可校验的资产导入与热替换工作台 | 兑现交互模型 §4 与多文件工程完整性 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-app/tests/plan013_workbench.rs`，执行 `cargo test -p forge-app --test plan013_workbench -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-MULTI-FILE-RENAME` | 建立包含 `src/front/app.at`、`src/scenes/village.at`、`src/items/herb.at` 的工程，执行跨文件符号与动作名重命名，再撤销与重开 | 三个文件的定义、引用与 `SourceIndex` 一致更新并编译通过，撤销恢复原引用 |
| `V-SCOPE-THREE-TIERS` | 分别以 `SingleInstance`（“这棵树”）、`ExplicitCollection`（“这一带的树”）、`GeneratorRule`（“今后生成的树”）提交预览与修改（含未确认与歧义请求） | 未确认集合/规则与歧义范围被明确拒绝并返回原因；确认后准确展示受影响集合/未来生成规则差异并只改授权范围 |
| `V-ASSET-WORKBENCH-IMPORT` | 导入合规许可 PNG 纹理并替换到活跃工程，再尝试导入无许可/越根/损坏格式的资产 | 合法资产生成合规 SHA-256、触发代次更新；无许可/越根/坏格式资产被拒绝且不污染原工程 |
| `V-WORKBENCH-FAULT-UNDO` | 在跨文件+资产组合 `Changeset` 提交中注入第 2 文件写入故障，恢复后再完整提交与撤销 | 故障触发 `RecoveryRequired` 并完整恢复前一版本零半成品；正常提交与撤销后工程源与资产严格对应 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 冻结跨文件索引与三级 `TargetScope` 契约，T-02 建立多文件测试夹具 |
| AC-02 / work | T-03、T-04 完成 `refactor.rs`、`TargetScope::GeneratorRule`、`scope.rs` 与 `assets.rs` |
| AC-03 / work | T-05 通过 `V-MULTI-*`/`V-SCOPE-*`/`V-ASSET-*`/`V-WORKBENCH-*` 并复跑 `fmt`/`clippy`/全工作区测试 |
| AC-04 / review | T-06 独立复核作用域越权拒绝、路径安全及多文件回滚完整性 |
| AC-05 / merge | T-07、T-08 沉淀 Spec、归档并 `--no-ff` 合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `forge-project::SourceIndex` 与 `forge-agent::TargetScope`，冻结多文件与规则契约至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）创建 `tests/plan013_workbench.rs` 与多文件工程夹具。[AC-01]
- [x] T-03 / work（T-02）实现 `crates/forge-project/src/refactor.rs` 跨文件索引与重命名、撤销。[AC-02]
- [x] T-04 / work（T-03）扩展 `TargetScope::GeneratorRule` 及 `forge-app::{scope, assets}` 工作台。[AC-02]
- [x] T-05 / work（T-04）打通 `plan013_workbench` 4 用例，复跑 `fmt`、`clippy` 与全工作区回归。[AC-03]
- [x] T-06 / review（T-05 停写）独立审阅权限门禁、资产安全边界与故障原子回滚。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新文档并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试、运行 `wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-013/auto-forge`，分支 `codex/plan-forge-013-dev`，记录目录 `D:/autostack/plan-artifacts/plan-013/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-013 r1 · outcome: pass（规划静态检查，未执行产品验证）。依赖 DAG 与安全边界已核。next: work，PLAN-010 合入后按 T-01 启动。
2026-12-13 · stage: review/merge · PLAN-013 r1 · outcome: pass（`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与 `cargo test --workspace -- --test-threads=1` `70/70` 全绿，`docs/specs/multifile-scope-and-assets.md` 已沉淀并归档合入 `main`）。

## 10. 待澄清事项

T-01 须核实 `ace-core` 当前在单包多模块 `.at` 文件间的导入语法与跨文件检查规则，保证重命名解析 100% 复用 `LanguagePort` 而非正则盲改。
