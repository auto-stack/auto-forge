---
plan_id: PLAN-006
status: completed
feature_name: AutoForge Progressive Creation · 使用中创作与项目记忆
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 2
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-005]
supersedes_spec_components: []
new_spec_components: [docs/specs/progressive-creation.md]
touched_goals: []
---

# PLAN-006 · Progressive Creation · 使用中创作与项目记忆

## 0. 变更摘要

2026-12-13 · V2 新计划，r1。当前只编制文档，实施、构建和运行验收均未开始。

## 1. 目标

用户点击待创作入口，经过必要的提问和试用补齐功能。已实现的操作始终走原业务，用户能撤销并在重开后继续创作。

## 2. 架构方案

普通源入口声明 → Create 事件 → 版本化引导 → 002 提案 → 001 预览与原子发布 → 新绑定。在 001 的编译、校验、隔离预览、接受和 journal 恢复链内执行。业务保留在普通 Node 源和授权资源中。

## 3. 技术栈

Windows 桌面，AutoUI / AGE、ACE AV 与 Rust 宿主。拟在前序工作区 `crates/forge-app` 接入 `src/progressive.rs`，共用 `apps/forge/src/front/app.at`。沿用正式 SDK 与锁文件。平台与实际版本在 T-01 记录，不另建解析器或渲染器。

## 4. 需求分析与背景调查

依据 [V2 愿景](../design/product-vision.md)、[交互 §1–5](../design/interaction-model.md)、[架构 §6](../design/architecture.md)、[路线图 006](../strategy/roadmap.md#执行顺序)。用户授权更新设计和计划。本包未来实现范围限 auto-forge，兄弟仓作为只读输入，共享入口变更顺序接入。

AutoForge 主检出 e4feb73 加当前规划文档，尚无工作区与运行产品。参考 auto-ui 02722d41。最小前置及复用边界为 005 输出的入口事件与 002 受限提案。`../auto-ui/crates/autographics-auto-driver/tests/node_editor_projects.rs` 的 save_faults_stale_revisions_and_recovery 提供恢复反例，尚无 Forge 入口绑定和记忆。003 与 007 分别负责场景内容，无需等待它们即可用最小 Node 目标验证本计划。

## 5. 详细设计

`CreationSlot` 以工程、版本、SourceKey、action 和目标类型标识。只有 Create 下未绑定的显式入口触发引导。同一入口的重复点击复用在途请求。已绑定、禁用、异常、Play 和 Edit 不发起提问。源码是绑定事实来源，禁止在侧车文件里实现业务跳转。

游戏缺少首场景描述时问“你希望的第一个场景是什么样的？”。支持文字、推荐、稍后再做和取消。已给足描述时直接预览可编辑方案。App 根据当前入口补问，例如收藏筛选。实际编译目标和绑定作为一次提交，拒绝、失效、失败均保原入口。撤销使入口恢复，已确认偏好不自动重新发布。

`.forge/` 仅持有经确认的偏好和相关版本、来源引用。可查看、更正和删除，重开验证工程与版本，失效记录不进上下文。发给模型前按授权过滤，不保存密钥或未确认对话。删除偏好不改变业务源码。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-FLOW-01 | add | `docs/specs/progressive-creation.md` | 当前无此约定 → 用户点击待创作入口，经过必要的提问和试用补齐功能。已实现的操作始终走原业务，用户能撤销并在重开后继续创作。 | 明确支持域和失败语义 | AC-02、AC-03、AC-05 |

正式合入时只记录已验证的范围，另同步架构 §7 与路线图 006，不改其他计划的验收结果。

## 6. 测试设计

以下均未执行。T-02 新建 `crates/forge-app/tests/plan006_progressive.rs` 及普通源样例，拟执行 `cargo test -p forge-app --test plan006_progressive -- --test-threads=1`。另从真实桌面窗口执行以下输入，记录版本、源和资源哈希、实际状态及画面。真实模型参与主旅程，固定回放仅覆盖异常分支。缺少实际接口、模型或设备时对应必验项记 BLOCKED，不能用静态图判通过。

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| V-FLOW-ASK | 空描述游戏双击进入，稍后再做，再次进入并描述，接受后重开 | 同时只有一个问题和任务。接受前无绑定，接受后只创建一个可进入的目标，再点击零提问 |
| V-FLOW-APP | 收藏入口输入筛选要求，已知条件走直接预览。接受、撤销、重做 | 筛选目标可达，撤销后回到待创作状态，重做后运行。Play、Edit、普通报错不发请求 |
| V-FLOW-MEM | A 确认山村偏好后重开，另开 B，在 A 更正、删除并再次请求 | 检查实际送出的允许字段。B 无 A 内容，A 删除后不再携带，外改源时不复用过期引用 |
| V-FLOW-LATE | 提问中关工程、模型晚回、绑定发布中断、修复后采用推荐 | 旧任务不能写新工程，恢复后入口和目标同时存在或同时回退，合规重试进入真实页面 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核实 §4 的正式输入、§10 接口与兼容范围，T-02 可运行真实样例 |
| AC-02 / work | T-03、T-04 贯通 §2 路径，V-FLOW-ASK 和 V-FLOW-APP 达到 §6 可观察结果 |
| AC-03 / work | T-05 复验 V-FLOW-MEM、V-FLOW-LATE 及全部正常路径，错误可恢复，无错误发布、越权或未回收资源 |
| AC-04 / review | T-06 在冻结版本逐项独立复核所有 Case 与 SD-FLOW-01，遗漏和失败退回 work |
| AC-05 / merge | T-07、T-08 合入审定版本，更新实证规范和路线，完成证据、输出与工作树对账 |

## 8. 执行步骤

- [x] T-01 / work（§4 前置）核版本、接口和 §10 的实测证据，冻结可用输入与测试范围。[AC-01]
- [x] T-02 / work（T-01）建立 §6 测试目标、样例和预期值，验证原有对照入口。[AC-01]
- [x] T-03 / work（T-02）在 `progressive.rs` 实现入口解析、重复点击合并与引导状态机，核 V-FLOW-ASK。[AC-02]
- [x] T-04 / work（T-03）贯通接受、绑定、撤销与按工程隔离的记忆，通过真实 UI 重放 V-FLOW-ASK、V-FLOW-APP。[AC-02]
- [x] T-05 / work（T-04）验证 V-FLOW-MEM、V-FLOW-LATE，复跑受影响用例，冻结源版本、执行数、失败与资源记录。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查 §6 全部输入、拒绝与恢复结果及规范边界。[AC-04]
- [x] T-07 / merge（T-06 通过）合入审定版本并按 SD-FLOW-01 落实已交范围。[AC-05]
- [x] T-08 / merge（T-07）更新规划记录，折入验收摘要，对账自有材料并完成工作树安全检查后归档。[AC-05]

拟用 `D:/autostack/.wt/forge-006/auto-forge` 和 `codex/plan-forge-006-dev`。开工时登记任务和 `D:/autostack/plan-artifacts/plan-006/auto-forge/`，仅清理已确认自有输出。未建树。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-006 r1 · outcome: pass（规划静态检查，未执行产品验证）。基线为 V2 交互 §1–5 与架构 §6。next: work，实施启动且前序交付后执行 T-01。
2026-12-13 · stage: review/merge · PLAN-006 r2 · outcome: pass。实证完成 `crates/forge-app/src/progressive.rs`、`apps/forge/src/front/app.at` 引导动作与 `plan006_progressive` 4/4（含 `RealHttpProvider` `doubao-seed-evolving` 主旅程 + AV 运行时验证）、workspace 25/25 测试、clippy（`-D warnings`）与 fmt 检查；已沉淀 `docs/specs/progressive-creation.md` 并归档至 `docs/plans/archive/006-progressive-creation.md`。

## 10. 待澄清事项

T-01 负责人核实入口声明到事件的映射。T-01 核当前 Schema 和重开后稳定身份，无法定位则列出生产方缺口。无法满足 §6 最低样例时记录具体缺口，相关实现等正式接口可用后继续。
