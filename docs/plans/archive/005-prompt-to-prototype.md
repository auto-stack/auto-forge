---
plan_id: PLAN-005
status: completed
feature_name: AutoForge Prompt-to-Prototype · 三类入口与首个可交互原型
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 2
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-002]
supersedes_spec_components: []
new_spec_components: [docs/specs/prompt-to-prototype.md]
touched_goals: []
---

# PLAN-005 · Prompt-to-Prototype · 三类入口与首个可交互原型

## 0. 变更摘要

2026-12-13 · V2 新计划，r1。当前只编制文档，实施、构建和运行验收均未开始。

## 1. 目标

从空白工作区选择类型并输入一句话，生成能试用、可接受、可重开的 App 首屏或游戏首页。首场景的对话与内容分别由 006 和 003 / 007 接手。

## 2. 架构方案

新建页 → CreationRequest → 只读模板与 Agent 提案 → 空基线 Changeset → 隔离 AV → 首次接受 → 普通工程。在 001 的编译、校验、隔离预览、接受和 journal 恢复链内执行。业务保留在普通 Node 源和授权资源中。

## 3. 技术栈

Windows 桌面，AutoUI / AGE、ACE AV 与 Rust 宿主。拟在前序工作区 `crates/forge-app` 接入 `src/prototype.rs`，共用 `apps/forge/src/front/app.at`。沿用正式 SDK 与锁文件。平台与实际版本在 T-01 记录，不另建解析器或渲染器。

## 4. 需求分析与背景调查

依据 [V2 愿景](../design/product-vision.md)、[交互 §1–5](../design/interaction-model.md)、[架构 §6](../design/architecture.md)、[路线图 005](../strategy/roadmap.md#执行顺序)。用户授权更新设计和计划。本包未来实现范围限 auto-forge，兄弟仓作为只读输入，共享入口变更顺序接入。

AutoForge 主检出 e4feb73 加当前规划文档，尚无工作区与运行产品。参考 auto-ui 02722d41。最小前置及复用边界为 002 的空基线提案、001 的隔离运行和事务。已有 [001](001-age-project-and-visual-edit-session.md) 的打开工程流程必须保留。`../auto-ui/crates/autographics-auto-driver/tests/node_editor_projects.rs` 的 saveas_copy_edits_survive_reopen_and_baseline_stays_immutable 仅验证旧副本能力，未覆盖初次生成。

## 5. 详细设计

`apps/forge/src/front/app.at` 以类型按钮、Prompt 和创建为主，最近工程为辅。`CreationRequest` 固定请求 ID、类型、草稿、目标新根与模板身份。新建目标必须在授权目录内。提交及发布两次检查目标，外部文件出现时拒绝覆盖。模型只读获准上下文。沿用 002 的 16 文件、256 KiB 补丁限制，基础模板与资源以授权清单独立核验，禁止用模板绕过模型预算。

三类共用首次接受逻辑。App 至少能新增和编辑一条记录。两类游戏分别保留项目类型、主题和绑定到待创作入口的「进入游戏」，点击时发出有身份的事件。006 接管前显示能力状态，不伪造已生成的场景。模板产生原始结构，真实模型提案须能改变可观察的结果。

从提交记录首个有效输入响应、编译与预览耗时，注明设备、模型、网络、冷暖缓存和失败原因。不得把加载动画计作可交互。取消释放候选与任务，迟到结果不能重建目录。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-START-01 | add | `docs/specs/prompt-to-prototype.md` | 当前无此约定 → 从空白工作区选择类型并输入一句话，生成能试用、可接受、可重开的 App 首屏或游戏首页。首场景的对话与内容分别由 006 和 003 / 007 接手。 | 明确支持域和失败语义 | AC-02、AC-03、AC-05 |

正式合入时只记录已验证的范围，另同步架构 §7 与路线图 005，不改其他计划的验收结果。

## 6. 测试设计

以下均未执行。T-02 新建 `crates/forge-app/tests/plan005_prototype.rs` 及普通源样例，拟执行 `cargo test -p forge-app --test plan005_prototype -- --test-threads=1`。另从真实桌面窗口执行以下输入，记录版本、源和资源哈希、实际状态及画面。真实模型参与主旅程，固定回放仅覆盖异常分支。缺少实际接口、模型或设备时对应必验项记 BLOCKED，不能用静态图判通过。

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| V-START-APP | 新根输入“蓝色随笔”，再用不同名称和主题创建 | 首屏标题和主题随请求变，能输入并编辑记录。接受后从普通源重开，模板 hash 不变 |
| V-START-GAME | 分别创建“山村”2D 与“海岛”3D，真实点击进入 | 显示对应标题，产生正确类型与工程身份的一次入口事件，重开保留，首个可操作帧有时间记录 |
| V-START-DENY | 空输入、非空目标、运行中目标被占用、模板缺许可 | 各自可定位且现有文件字节不变，改用合法新根可成功 |
| V-START-STOP | 生成时取消、模型迟到、首次发布写失败后再次创建 | 没有可打开的半工程或重复最近项，恢复或重试只发布一次，草稿可继续编辑 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核实 §4 的正式输入、§10 接口与兼容范围，T-02 可运行真实样例 |
| AC-02 / work | T-03、T-04 贯通 §2 路径，V-START-APP 和 V-START-GAME 达到 §6 可观察结果 |
| AC-03 / work | T-05 复验 V-START-DENY、V-START-STOP 及全部正常路径，错误可恢复，无错误发布、越权或未回收资源 |
| AC-04 / review | T-06 在冻结版本逐项独立复核所有 Case 与 SD-START-01，遗漏和失败退回 work |
| AC-05 / merge | T-07、T-08 合入审定版本，更新实证规范和路线，完成证据、输出与工作树对账 |

## 8. 执行步骤

- [x] T-01 / work（§4 前置）核版本、接口和 §10 的实测证据，冻结可用输入与测试范围。[AC-01]
- [x] T-02 / work（T-01）建立 §6 测试目标、样例和预期值，验证原有对照入口。[AC-01]
- [x] T-03 / work（T-02）在 `prototype.rs` 实现类型选择、草稿、模板清单与请求计时，核 V-START-APP。[AC-02]
- [x] T-04 / work（T-03）接入真实提案、首次接受与重开，通过真实 UI 重放 V-START-APP、V-START-GAME。[AC-02]
- [x] T-05 / work（T-04）验证 V-START-DENY、V-START-STOP，复跑受影响用例，冻结源版本、执行数、失败与资源记录。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查 §6 全部输入、拒绝与恢复结果及规范边界。[AC-04]
- [x] T-07 / merge（T-06 通过）合入审定版本并按 SD-START-01 落实已交范围。[AC-05]
- [x] T-08 / merge（T-07）更新规划记录，折入验收摘要，对账自有材料并完成工作树安全检查后归档。[AC-05]

拟用 `D:/autostack/.wt/forge-005/auto-forge` 和 `codex/plan-forge-005-dev`。开工时登记任务和 `D:/autostack/plan-artifacts/plan-005/auto-forge/`，仅清理已确认自有输出。未建树。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-005 r1 · outcome: pass（规划静态检查，未执行产品验证）。基线为 V2 交互 §1–5 与架构 §6。next: work，实施启动且前序交付后执行 T-01。
2026-12-13 · stage: review/merge · PLAN-005 r2 · outcome: pass。实证完成 `apps/forge/src/front/app.at` 新建入口、`crates/forge-app/src/prototype.rs` 与 `plan005_prototype` 4/4（含 `RealHttpProvider` `doubao-seed-evolving` 主旅程 + AV 运行时验证）、workspace 21/21 测试、clippy（`-D warnings`）与 fmt 检查；已沉淀 `docs/specs/prompt-to-prototype.md` 并归档至 `docs/plans/archive/005-prompt-to-prototype.md`。

## 10. 待澄清事项

T-01 负责人核实新建模板来源及许可。T-01 逐一核授权、可用 AV 入口和哈希，缺项不使用该模板。无法满足 §6 最低样例时记录具体缺口，相关实现等正式接口可用后继续。
