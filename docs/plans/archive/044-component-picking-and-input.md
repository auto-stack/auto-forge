---
plan_id: PLAN-044
status: archived
delivery_status: completed
delivered_commit: c199153ee7f93d0cea8f56f3bd2fdda842790ccf
feature_name: 真实组件拾取与统一输入路由
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 4
total_steps: 4
depends_on: [auto-forge/PLAN-043]
supersedes_spec_components: []
new_spec_components: [docs/specs/component-picking-and-input.md]
touched_goals: []
---

# PLAN-044 · 真实组件拾取与统一输入路由

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

App 根据本帧布局、裁剪与实例映射到选中目标，空白清选，目标不可可靠修改时只读。 普通操作和编辑手势单接收者，处理工具遮挡、键盘焦点、滚轮与游戏按键。 Player 传递文本、输入法和滚轮事件，按键和焦点丢失清理。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../../strategy/roadmap.md)、[交互模型 §2–4](../../design/interaction-model.md)、[架构 §2–4](../../design/architecture.md)、[既有规范一](../../specs/windowed-pointer-routing.md)及[既有规范二](../../specs/desktop-interactive-authoring-ui.md)。基线 6a0d035。App 命中使用固定矩形且未命中会选择首个字段，覆盖层按是否显示抢占键盘。 前置 PLAN-043，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-studio/src/{studio_app,compositor}.rs、forge-player/src/runtime_ui.rs、forge-runtime/src/{preview,selection}.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-PICK-01 → docs/specs/component-picking-and-input.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。用第二个控件和空白作对照，断言对象身份和业务事件次数，重绘或滚动后复查。
- V-02 → AC-02。编辑手势禁止触发产品，模态独占，Space 与方向键按真实命名映射。
- V-03 → AC-03。用窗口事件转换单测和 Player 编译验证，区分脚本动作与系统输入法实机验收。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　App 根据本帧布局、裁剪与实例映射到选中目标，空白清选，目标不可可靠修改时只读。
- AC-02 / work　普通操作和编辑手势单接收者，处理工具遮挡、键盘焦点、滚轮与游戏按键。
- AC-03 / work　Player 传递文本、输入法和滚轮事件，按键和焦点丢失清理。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-044/auto-forge。

- [x] T-01 / work（PLAN-043 后）按 §5 修复第一条路径，V-01，AC-01。
- [x] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [x] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [x] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-PICK-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-044 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

2026-12-19 · stage: work · 在 5e99745 上启动。

2026-12-19 · stage: work · PLAN-044 r1 · outcome: pass · T-01 至 T-04，AC-01 至 AC-04。codex/forge-043-047，§8 工作树，基线 7b3742d 与上项提交。实现和此记录同一提交。独立复审和主线合入待后续安排。

核验真实布局同名第二按钮、业务事件单次派发、滚动裁剪、层级树、125% 缩放及 3D 投影。输入法覆盖事件转换，不代表人工跨语言输入法或跨屏验证。新增直接引用 iced_winit 0.14.1，Player 19 项直接依赖，未引入编辑器。使用既有只读依赖。等待其他编译约 153 秒，首次预编译 36.601 秒，首轮 19 项通过（15.052 秒），后补层级、模态范围验证。

采用 Cargo test 增量 profile 并以 --locked --offline --no-run 预编译下列目标，耗时 11.8673548 秒。逐例 --exact --test-threads=1，24 项通过，执行总计 16.38094 秒。独立进程计时含启动、夹具和清理，不另拆清理时间。证据为 §8 目录内 p44b.log、t44b.json。

| 验证目标 | 执行 | 排除 | 发现（秒） | 含发现的总耗时（秒） |
|---|---|---|---|---|
| forge-player | 2 | 0 | 0.00465 | 0.0141 |
| forge_studio | 4 | 2 | 0.00641 | 0.02413 |
| forge_runtime | 1 | 17 | 0.00477 | 0.01002 |
| plan044_source_keys | 3 | 0 | 0.00491 | 0.2924 |
| plan044_component_pick | 1 | 0 | 0.06396 | 1.0516 |
| plan020_window_routing | 4 | 0 | 0.072 | 6.76427 |
| plan016_authoring_ui | 4 | 0 | 0.07005 | 4.25656 |
| plan023_creator_panels | 5 | 0 | 0.28669 | 3.96069 |

新增及重点用例计时

- forge-player / runtime_ui::input::tests::plan044_named_and_rebound_keys_release_without_extra_press　0.00427 秒
- forge-player / runtime_ui::input::tests::plan044_widget_ime_scroll_and_focus_events　0.00515 秒
- forge_studio / compositor::plan044_window_input::focus_and_scroll_are_surface_local　0.00434 秒
- forge_studio / compositor::plan044_window_input::ime_commits_once_and_ignores_unfocused_input　0.00428 秒
- forge_studio / compositor::plan044_window_input::named_keys_reach_the_actual_game_input_map　0.00464 秒
- forge_studio / product_pick::plan044_nested_scroll_clips_and_restores_siblings　0.00443 秒
- forge_runtime / view3d_gpu::plan044_projection_and_ray_round_trip_at_scaled_dpi　0.00524 秒
- plan044_source_keys / duplicated_buttons_and_direct_properties_rewrite_only_the_selected_span　0.11245 秒
- plan044_source_keys / opposite_conditional_branches_with_the_same_label_have_different_keys　0.06906 秒
- plan044_source_keys / plain_and_styled_text_use_av_leaf_indices_and_dynamic_text_is_read_only　0.10596 秒
- plan044_component_pick / real_layout_distinguishes_duplicate_buttons_and_blank_space　0.98762 秒

### 2026-12-19 · 终审与回归

- stage: review · PLAN-044 r1 · 初审 needs_fix · 基线 d1ee055。问题与回放见[联合终审](../../reviews/043-047-final.md)。
- stage: review · review_scope: final · outcome: pass · 审批基线 7b3742d · reviewed_commit: `6613291e5f1255f9c4637f061412a7d832d6787b`。独立静态复核 fresh_delivery。T-01 至 T-04 及 AC-01 至 AC-04 全部通过，适用 SD-PICK-01。下一步核验主线合入与归档。
- stage: regress · outcome: pass · [批次清单、逐项耗时和限制](../../reports/043-047-regression.md)。同一联合批次共 259 项本地与 11 项真实模型通过，新增项最长 3.64538 秒。

### 2026-12-19 · 主线交付

- stage: merge · prepared · r1 的四项任务及四项验收已复核。主线基线 `6a0d035dc7898936be5374356ef518cfbad2ffe2`，受审版本 `6613291e5f1255f9c4637f061412a7d832d6787b`，其后只新增终审、回归与状态记录。
- landed · 主线变基前后提交不变，快进至 `c199153ee7f93d0cea8f56f3bd2fdda842790ccf`。canonical_verified · 对照受审版本校验代码与 14 份说明，包含 SD-PICK-01，无差异。
- archived · completed 4/4 · [交付报告](../../reports/043-047-delivery.md) · [路线图](../../strategy/roadmap.md) · 归档提交 `e42bde53d068daa5d8eadfc8364f90547ee0a4bd`。
- cleaned · outcome: pass · 2026-12-19 已推送远程 main。已删除合并分支，保留主工作树。复核 §8 暂存目录归属及链接后完成清理，确认路径不存在，已核销 FORGE-043-047-SCRATCH。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
