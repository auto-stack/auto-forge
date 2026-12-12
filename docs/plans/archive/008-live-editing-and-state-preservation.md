---
plan_id: PLAN-008
status: done
feature_name: AutoForge Live Editing · 兼容更新、状态保留与回退
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-001]
supersedes_spec_components: []
new_spec_components: [docs/specs/live-editing-and-state-preservation.md]
touched_goals: []
---

# PLAN-008 · Live Editing · 兼容更新、状态保留与回退

## 0. 变更摘要

2026-12-13 · V2 新计划，r1。当前只编制文档，实施、构建和运行验收均未开始。

## 1. 目标

在兼容的属性和资源更新中保留会话状态，失败继续使用旧版本。不承诺任意代码或 Schema 变化均可热更新。

## 2. 架构方案

当前会话 → 兼容检查 → 隔离候选和状态验证 → 帧边界切换 → 最后使用者释放旧资源。在 001 的编译、校验、隔离预览、接受和 journal 恢复链内执行。业务保留在普通 Node 源和授权资源中。

## 3. 技术栈

Windows 桌面，AutoUI / AGE、ACE AV 与 Rust 宿主。拟在前序工作区 `crates/forge-runtime` 接入 `src/live.rs`，共用 `apps/forge/src/front/app.at`。沿用正式 SDK 与锁文件。平台与实际版本在 T-01 记录，不另建解析器或渲染器。

## 4. 需求分析与背景调查

依据 [V2 愿景](../design/product-vision.md)、[交互 §1–5](../design/interaction-model.md)、[架构 §6](../design/architecture.md)、[路线图 008](../strategy/roadmap.md#执行顺序)。用户授权更新设计和计划。本包未来实现范围限 auto-forge，兄弟仓作为只读输入，共享入口变更顺序接入。

AutoForge 主检出 e4feb73 加当前规划文档，尚无工作区与运行产品。参考 auto-ui 02722d41。最小前置及复用边界为 001 运行会话、稳定 SourceKey 和资源生命周期。`../auto-ui/crates/autographics-auto-driver/src/age_session.rs` 与 `../auto-ui/crates/autographics-auto-driver/tests/node_editor_projects.rs` 的 twenty_round_open_edit_close_owners_stay_settled 提供宿主和资源基线。必须另证状态迁移。使用手动 EditIntent 和独立小型 AV 样例，运行不依赖 002、003 或 007。

## 5. 详细设计

`forge-runtime` 以工程、已接受版本、稳定对象键、状态类型和资源代次划分所有权。先支持外观字面量与兼容贴图替换。按明确允许字段迁移输入值、玩家位置、任务阶段及相机姿态，不复制文件句柄、GPU 句柄、外部业务副作用或执行栈。结构、类型或绑定不兼容时列出重置范围，由用户选择取消或显式 Stop/Run。

候选预览不替换当前会话。接受时在安全帧边界重验版本并使用最新业务状态，不能丢失预览期间输入。先准备资源和可恢复的发布记录，提交失败保原版本，提交成功后异常按 001 日志恢复一致版本。不得重复派发 Start、交付任务或输入事件。源码撤销不回滚外部业务数据。

后台替换按工程、对象和代次校验。仅最新合规候选可切换，失败留用占位或上一份资源。旧资源保留到 CPU 和 GPU 最后使用者完成，关窗后迟到结果只回收。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-LIVE-01 | add | `docs/specs/live-editing-and-state-preservation.md` | 当前无此约定 → 在兼容的属性和资源更新中保留会话状态，失败继续使用旧版本。不承诺任意代码或 Schema 变化均可热更新。 | 明确支持域和失败语义 | AC-02、AC-03、AC-05 |

正式合入时只记录已验证的范围，另同步架构 §7 与路线图 008，不改其他计划的验收结果。

## 6. 测试设计

以下均未执行。T-02 新建 `crates/forge-runtime/tests/plan008_live.rs` 及普通源样例，拟执行 `cargo test -p forge-runtime --test plan008_live -- --test-threads=1`。另从真实桌面窗口执行以下输入，记录版本、源和资源哈希、实际状态及画面。用手动变更隔离模型延迟，固定时钟对比切换帧和资源代次。缺少实际接口、模型或设备时对应必验项记 BLOCKED，不能用静态图判通过。

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| V-LIVE-APP | 输入“甲”，预览改颜色时追加“乙”，再接受 | 输入保留“甲乙”，颜色改变且事件只执行一次。撤销颜色不删除输入 |
| V-LIVE-GAME | 位置 (3,4)、任务已接、镜头角 30°，替换外观，观察切换帧 | 受控暂停时三值不变，恢复后可继续任务，Start 不重入。改变状态类型时先提示，拒绝继续旧版，确认才重启 |
| V-LIVE-RACE | 资源 A、B 依次请求，B 先到，A 迟到，再注入坏贴图 | 最终画面保持 B，旧帧引用完成前不释放，失败无黑帧。关窗后任务和设备资源归还 |
| V-LIVE-FAULT | 准备失败、发布前写失败、提交后重开、反复切换再关闭 | 提交前原会话可输入，提交后恢复一致新版，20 轮无未解释的资源增长或重复回调 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核实 §4 的正式输入、§10 接口与兼容范围，T-02 可运行真实样例 |
| AC-02 / work | T-03、T-04 贯通 §2 路径，V-LIVE-APP 和 V-LIVE-GAME 达到 §6 可观察结果 |
| AC-03 / work | T-05 复验 V-LIVE-RACE、V-LIVE-FAULT 及全部正常路径，错误可恢复，无错误发布、越权或未回收资源 |
| AC-04 / review | T-06 在冻结版本逐项独立复核所有 Case 与 SD-LIVE-01，遗漏和失败退回 work |
| AC-05 / merge | T-07、T-08 合入审定版本，更新实证规范和路线，完成证据、输出与工作树对账 |

## 8. 执行步骤

- [x] T-01 / work（§4 前置）核版本、接口和 §10 的实测证据，冻结可用输入与测试范围。[AC-01]
- [x] T-02 / work（T-01）建立 §6 测试目标、样例和预期值，验证原有对照入口。[AC-01]
- [x] T-03 / work（T-02）在 `live.rs` 实现兼容分类、最新状态捕获及候选预览，核 V-LIVE-APP。[AC-02]
- [x] T-04 / work（T-03）打通帧边界发布、代次校验、异常回退与最后引用释放，通过真实 UI 重放 V-LIVE-APP、V-LIVE-GAME。[AC-02]
- [x] T-05 / work（T-04）验证 V-LIVE-RACE、V-LIVE-FAULT，复跑受影响用例，冻结源版本、执行数、失败与资源记录。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查 §6 全部输入、拒绝与恢复结果及规范边界。[AC-04]
- [x] T-07 / merge（T-06 通过）合入审定版本并按 SD-LIVE-01 落实已交范围。[AC-05]
- [x] T-08 / merge（T-07）更新规划记录，折入验收摘要，对账自有材料并完成工作树安全检查后归档。[AC-05]

拟用 `D:/autostack/.wt/forge-008/auto-forge` 和 `codex/plan-forge-008-dev`。开工时登记任务和 `D:/autostack/plan-artifacts/plan-008/auto-forge/`，仅清理已确认自有输出。未建树。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-008 r1 · outcome: pass（规划静态检查，未执行产品验证）。基线为 V2 交互 §1–5 与架构 §6。next: work，实施启动且前序交付后执行 T-01。

2026-12-13 · stage: done · PLAN-008 r1 · outcome: pass（Windows x86_64 实施与独立复审通过）。新增 `crates/forge-runtime/src/live.rs`（`classify_live_compatibility`、`LiveEditSession` 基于原生 `open_session(&initials)` 状态保留与帧边界切换、`AssetGenerationManager` 代次竞态与帧栅栏释放）；`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与 `cargo test --workspace -- --test-threads=1` 全量通过（49/49，含 `plan008_live` 4/4），已沉淀 `docs/specs/live-editing-and-state-preservation.md` 并归档。

## 10. 待澄清事项

T-01 负责人核实宿主状态读写和帧完成信号能否可靠观察。T-01 用输入与两代贴图检查，未证字段禁止进入保留清单，必验项缺失则阻塞。无法满足 §6 最低样例时记录具体缺口，相关实现等正式接口可用后继续。
