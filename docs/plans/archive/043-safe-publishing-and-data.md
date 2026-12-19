---
plan_id: PLAN-043
status: archived
delivery_status: completed
delivered_commit: c199153ee7f93d0cea8f56f3bd2fdda842790ccf
feature_name: 导出安全、数据保护与 AI 授权
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 4
total_steps: 4
depends_on: [auto-forge/PLAN-042]
supersedes_spec_components: []
new_spec_components: [docs/specs/safe-publishing-and-data.md]
touched_goals: []
---

# PLAN-043 · 导出安全、数据保护与 AI 授权

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

发布前保护已有内容，隔离临时目录，取消和实际发布结果一致，保留导入许可。 隔离运行数据与源码撤销，遇到不兼容修改等待用户决定。 遵守离线选项、显式范围与最少上下文，避免任务重号、迟到回调和中文错误导致的异常。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../../strategy/roadmap.md)、[交互模型 §2–4](../../design/interaction-model.md)、[架构 §2–4](../../design/architecture.md)、[既有规范一](../../specs/standalone-product-bundler.md)及[既有规范二](../../specs/agent-proposals-and-execution.md)。基线 6a0d035。导出目标可能整体被替换，撤销会恢复旧运行数据，离线偏好和组件范围存在绕过路径。 前置 PLAN-042，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-outputs/src/bundle.rs、forge-project/src/store.rs、forge-agent/src/runner.rs、forge-studio/src/{jobs,workbench,studio_app}.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-SAFE-01 → docs/specs/safe-publishing-and-data.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。临时空目录和含无关哨兵文件的目录分别验证通过与拒绝，取消不变更目标，MIT 资产重开仍保留许可。
- V-02 → AC-02。修改源码后撤销，新增的任务在重开时仍存在，不兼容手动保存可取消。
- V-03 → AC-03。本地无网络替身检查离线及 scope 边界，验证 UTF-8 失败回复和不同任务身份。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　发布前保护已有内容，隔离临时目录，取消和实际发布结果一致，保留导入许可。
- AC-02 / work　隔离运行数据与源码撤销，遇到不兼容修改等待用户决定。
- AC-03 / work　遵守离线选项、显式范围与最少上下文，避免任务重号、迟到回调和中文错误导致的异常。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-043/auto-forge。

- [x] T-01 / work（PLAN-042 后）按 §5 修复第一条路径，V-01，AC-01。
- [x] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [x] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [x] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-SAFE-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-043 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

2026-12-19 · stage: work · 以 7b3742d 的 §1–8 为基线启动。auto-ui 39ac8828，auto-lang a69ade36，两者均仅作为本地只读输入。

2026-12-19 · stage: work · PLAN-043 r1 · outcome: pass · T-01 至 T-04，AC-01 至 AC-04。codex/forge-043-047，§8 工作树，基线 7b3742d 与上项提交。实现和此记录同一提交。独立复审和主线合入待后续安排。

发布拒绝非空非自有目录和混入文件，取消前检查、许可重开、故障回滚、保留业务数据和手动重置均有正反例。离线、范围和任务身份使用本地替身验证，不执行 002/005 的三项真实模型调用。准备阶段先遇到事务接口过渡编译失败（65.686 秒），再遇到上游 ItemDef 扩展（47.345 秒），已按 Equipment 及兼容默认值补齐。同步 agp 的三条锁文件依赖。首次成功预编译 26.770 秒，25 项通过（5.253 秒），追加覆盖后结果如下。

采用 Cargo test 增量 profile 并以 --locked --offline --no-run 预编译下列目标，耗时 17.5436826 秒。逐例 --exact --test-threads=1，34 项通过，执行总计 9.09161 秒。独立进程计时含启动、夹具和清理，不另拆清理时间。证据为 §8 目录内 p43d.log、t43d.json。

| 验证目标 | 执行 | 排除 | 发现（秒） | 含发现的总耗时（秒） |
|---|---|---|---|---|
| forge_project | 1 | 0 | 0.00655 | 0.10375 |
| forge_studio | 2 | 0 | 0.00713 | 0.08252 |
| forge_outputs | 3 | 0 | 0.0062 | 0.04446 |
| forge_agent | 1 | 0 | 0.00618 | 0.0226 |
| plan001_project | 5 | 0 | 0.00668 | 0.9267 |
| plan002_agent | 7 | 1 | 0.00712 | 1.31258 |
| plan005_prototype | 2 | 2 | 0.00714 | 1.30334 |
| plan043_safe_edit | 1 | 0 | 0.00981 | 0.32363 |
| plan043_data | 4 | 0 | 0.00935 | 0.61542 |
| plan043_ai_scope | 2 | 0 | 0.11737 | 0.60991 |
| plan043_ai_ui | 2 | 0 | 0.22555 | 0.65675 |
| plan013_workbench | 4 | 0 | 0.13304 | 3.08012 |

新增及重点用例计时

- forge_project / store::tests::interrupted_undo_recovers_deleted_asset_and_history　0.09718 秒
- forge_studio / export_modal::tests::plan043_export_preserves_declared_license_and_excludes_unrelated_files　0.07062 秒
- forge_studio / jobs::tests::plan043_late_cancel_keeps_the_commit_result　0.00476 秒
- forge_outputs / publish::tests::plan043_competing_publication_cannot_take_the_destination_lock　0.01017 秒
- forge_outputs / publish::tests::plan043_publish_checks_ownership_cancellation_and_player_data　0.01773 秒
- forge_outputs / publish::tests::plan043_publish_rejects_unowned_and_protected_paths　0.01034 秒
- forge_agent / provider::plan043_unicode_errors_and_private_live_data　0.0164 秒
- plan043_safe_edit / manual_save_preserves_draft_until_explicit_reset　0.31379 秒
- plan043_data / invalid_candidate_and_interrupted_metadata_commit_leave_prior_state_recoverable　0.13836 秒
- plan043_data / legacy_manifest_and_unmanaged_files_are_not_assigned_licenses　0.11513 秒
- plan043_data / provenance_survives_reopen_undo_redo_and_source_package_roundtrip　0.19072 秒
- plan043_data / source_history_preserves_runtime_data_and_independent_design_saves　0.16181 秒
- plan043_ai_scope / distinct_jobs_and_exact_clarification_targets　0.0784 秒
- plan043_ai_scope / scoped_context_rejects_wrong_identity_unknown_targets_and_unrelated_edits　0.41412 秒
- plan043_ai_ui / late_launcher_cancel_does_not_clear_the_next_request　0.13557 秒
- plan043_ai_ui / offline_and_scope_checks_precede_provider_dispatch　0.2956 秒

### 2026-12-19 · 终审与回归

- stage: review · PLAN-043 r1 · 初审 needs_fix · 基线 d1ee055。问题与回放见[联合终审](../../reviews/043-047-final.md)。
- stage: review · review_scope: final · outcome: pass · 审批基线 7b3742d · reviewed_commit: `6613291e5f1255f9c4637f061412a7d832d6787b`。独立静态复核 fresh_delivery。T-01 至 T-04 及 AC-01 至 AC-04 全部通过，适用 SD-SAFE-01。下一步核验主线合入与归档。
- stage: regress · outcome: pass · [批次清单、逐项耗时和限制](../../reports/043-047-regression.md)。同一联合批次共 259 项本地与 11 项真实模型通过，新增项最长 3.64538 秒。

### 2026-12-19 · 主线交付

- stage: merge · prepared · r1 的四项任务及四项验收已复核。主线基线 `6a0d035dc7898936be5374356ef518cfbad2ffe2`，受审版本 `6613291e5f1255f9c4637f061412a7d832d6787b`，其后只新增终审、回归与状态记录。
- landed · 主线变基前后提交不变，快进至 `c199153ee7f93d0cea8f56f3bd2fdda842790ccf`。canonical_verified · 对照受审版本校验代码与 14 份说明，包含 SD-SAFE-01，无差异。
- archived · completed 4/4 · [交付报告](../../reports/043-047-delivery.md) · [路线图](../../strategy/roadmap.md) · 归档提交 `e42bde53d068daa5d8eadfc8364f90547ee0a4bd`。
- cleaned · outcome: pass · 2026-12-19 已推送远程 main。已删除合并分支，保留主工作树。复核 §8 暂存目录归属及链接后完成清理，确认路径不存在，已核销 FORGE-043-047-SCRATCH。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
