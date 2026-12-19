---
plan_id: PLAN-046
status: archived
delivery_status: completed
delivered_commit: c199153ee7f93d0cea8f56f3bd2fdda842790ccf
feature_name: App、2D、3D 视觉统一与独立运行体验
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 4
total_steps: 4
depends_on: [auto-forge/PLAN-045]
supersedes_spec_components: []
new_spec_components: [docs/specs/clean-product-surfaces.md]
touched_goals: []
---

# PLAN-046 · App、2D、3D 视觉统一与独立运行体验

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

移除 App 宿主标题、状态和留白，保留产品自身主题与内容，清理启动器工程性提示。 2D/3D 只保留玩法 HUD，诊断按需显示，对齐两端物理时间和检查点。 收紧 3D 交付物的源码边界，兼容读取旧产物，验证独立运行。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../../strategy/roadmap.md)、[交互模型 §2–4](../../design/interaction-model.md)、[架构 §2–4](../../design/architecture.md)、[既有规范一](../../specs/rich-product-rendering.md)及[既有规范二](../../specs/3d-cold-player-and-skybeacon-showcase.md)。基线 6a0d035。Studio 和 Player 强加了工程标题、状态和坐标，独立 3D 运行还依赖 .at。 前置 PLAN-045，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-studio/src/studio_app.rs、forge-player/src/{runtime_ui,main,gameplay3d_cold}.rs、forge-outputs/src/{ac,a2r,bundle}.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-SURFACE-01 → docs/specs/clean-product-surfaces.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。对照产品界面和默认工作区，检查有无宿主诊断和强制交互按钮。
- V-02 → AC-02。固定时间输入在不同刷新率下得到相同物理步数，检查点复位与重开区分。
- V-03 → AC-03。检查双后端打包和加载路径，验证新 3D 输出不携带普通工程源文件及缺数据失败。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　移除 App 宿主标题、状态和留白，保留产品自身主题与内容，清理启动器工程性提示。
- AC-02 / work　2D/3D 只保留玩法 HUD，诊断按需显示，对齐两端物理时间和检查点。
- AC-03 / work　收紧 3D 交付物的源码边界，兼容读取旧产物，验证独立运行。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-046/auto-forge。

- [x] T-01 / work（PLAN-045 后）按 §5 修复第一条路径，V-01，AC-01。
- [x] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [x] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [x] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-SURFACE-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-046 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

2026-12-19 · stage: work · 按序承接 9ae7578 的界面和点选路径。

2026-12-19 · stage: work · PLAN-046 r1 · outcome: pass · T-01 至 T-04，AC-01 至 AC-04。codex/forge-043-047，§8 工作树，基线 7b3742d 与上项提交。实现和此记录同一提交。独立复审和主线合入待后续安排。

承接 9ae7578。与 PLAN-045 共用 p46c 的准备，试用、HUD、属性面板和物理回放均验证通过。另以 cargo build --offline --locked -p forge-player -p forge-studio 预建独立程序（apps46.log，9.41 秒），设置现有 ACE_TEXT_RUNTIME_LIB，避免隐式构建 Cargo 工作区。集成组 integrate46.json 6/6，36.19275 秒。014 AC/A2R、AV 对照和遥测 4/4（发现 0.431 秒，含发现 18.54 秒，A2R 生成临时产品 DLL），025 GLB 独立 AC 1/1（发现 0.1748 秒，含发现 3.56 秒），042 中文路径 SkyBeacon 冷运行至胜利 1/1（发现 0.35473 秒，含发现 14.08 秒）。042 为既有长链用例，单例 13.73 秒，本次新增用例均小于 10 秒。无历史完整安装包试跑，兼容入口只做单测。新 3D 描述保留可还原的运行语义，不提供保密性。cargo fmt -- --check、git diff --check 通过。

采用 Cargo test 增量 profile 并以 --locked --offline --no-run 预编译下列目标，耗时 62.4359237 秒。逐例 --exact --test-threads=1，19 项通过，执行总计 9.24993 秒。独立进程计时含启动、夹具和清理，不另拆清理时间。证据为 §8 目录内 p46c.log、t46c.json。

| 验证目标 | 执行 | 排除 | 发现（秒） | 含发现的总耗时（秒） |
|---|---|---|---|---|
| forge-player | 6 | 2 | 0.01193 | 0.04398 |
| forge_runtime | 5 | 16 | 0.01537 | 0.0596 |
| forge_studio | 1 | 9 | 0.06229 | 0.12518 |
| forge_outputs | 2 | 3 | 0.00617 | 0.3541 |
| plan039_3d_physics_and_camera | 2 | 0 | 0.08359 | 3.34589 |
| plan040_3d_gameplay_and_studio | 2 | 0 | 0.0702 | 3.28989 |
| plan038_windows_acceptance | 1 | 1 | 0.08604 | 2.02411 |

新增及重点用例计时

- forge-player / gameplay3d_cold::play3d_clock::tests::plan046_clock_keeps_fraction_and_buffers_one_jump　0.00561 秒
- forge-player / gameplay3d_cold::replay_tests::plan046_fall_uses_checkpoint_and_restart_uses_original_spawn　0.00716 秒
- forge-player / gameplay3d_cold::replay_tests::plan046_same_replay_at_different_refresh_rates　0.00508 秒
- forge-player / runtime_ui::plan046_player::plan046_false_if_renders_else_and_live_text　0.00497 秒
- forge-player / runtime_ui::plan046_player::plan046_replay_f3_and_restart_are_edge_triggered　0.00465 秒
- forge-player / runtime_ui::plan046_player::plan046_scene_debug_requires_opt_in　0.00453 秒
- forge_runtime / physics3d::play3d_clock::tests::plan046_clock_keeps_fraction_and_buffers_one_jump　0.00741 秒
- forge_runtime / physics3d::replay_tests::plan046_fall_uses_checkpoint_and_restart_uses_original_spawn　0.02006 秒
- forge_runtime / physics3d::replay_tests::plan046_same_replay_at_different_refresh_rates　0.00647 秒
- forge_studio / launcher::plan046_keep_explicit_title_without_the_prompt　0.06288 秒
- forge_outputs / project_scene::tests::plan046_descriptor_round_trips_typed_scene_without_project_source　0.18625 秒
- forge_outputs / project_scene::tests::plan046_missing_or_corrupt_descriptor_is_rejected　0.16165 秒

### 2026-12-19 · 终审与回归

- stage: review · PLAN-046 r1 · 初审 needs_fix · 基线 d1ee055。问题与回放见[联合终审](../../reviews/043-047-final.md)。
- stage: review · review_scope: final · outcome: pass · 审批基线 7b3742d · reviewed_commit: `6613291e5f1255f9c4637f061412a7d832d6787b`。独立静态复核 fresh_delivery。T-01 至 T-04 及 AC-01 至 AC-04 全部通过，适用 SD-SURFACE-01。下一步核验主线合入与归档。
- stage: regress · outcome: pass · [批次清单、逐项耗时和限制](../../reports/043-047-regression.md)。同一联合批次共 259 项本地与 11 项真实模型通过，新增项最长 3.64538 秒。

### 2026-12-19 · 主线交付

- stage: merge · prepared · r1 的四项任务及四项验收已复核。主线基线 `6a0d035dc7898936be5374356ef518cfbad2ffe2`，受审版本 `6613291e5f1255f9c4637f061412a7d832d6787b`，其后只新增终审、回归与状态记录。
- landed · 主线变基前后提交不变，快进至 `c199153ee7f93d0cea8f56f3bd2fdda842790ccf`。canonical_verified · 对照受审版本校验代码与 14 份说明，包含 SD-SURFACE-01，无差异。
- archived · completed 4/4 · [交付报告](../../reports/043-047-delivery.md) · [路线图](../../strategy/roadmap.md) · 归档提交 `e42bde53d068daa5d8eadfc8364f90547ee0a4bd`。
- cleaned · outcome: pass · 2026-12-19 已推送远程 main。已删除合并分支，保留主工作树。复核 §8 暂存目录归属及链接后完成清理，确认路径不存在，已核销 FORGE-043-047-SCRATCH。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
