---
plan_id: PLAN-045
status: archived
delivery_status: completed
delivered_commit: c199153ee7f93d0cea8f56f3bd2fdda842790ccf
feature_name: 纯产品默认界面与按需 Toolkit
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 4
total_steps: 4
depends_on: [auto-forge/PLAN-044]
supersedes_spec_components: []
new_spec_components: [docs/specs/product-only-context-toolkit.md]
touched_goals: []
---

# PLAN-045 · 纯产品默认界面与按需 Toolkit

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

默认与清选后只展示产品，无工具栏、AI、检查器和工具占位。 仅选中有效组件才显示对应的就近工具，可按需展开属性或 AI，单次编辑只改目标。 保留键盘及鼠标可达的全局命令，Esc 或点空白收起，Play 隐藏工具。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../../strategy/roadmap.md)、[交互模型 §2–4](../../design/interaction-model.md)、[架构 §2–4](../../design/architecture.md)、[既有规范一](../../specs/minimalist-ui-and-menu-modals.md)及[既有规范二](../../specs/desktop-studio-shell.md)。基线 6a0d035。028 强制显示顶栏、AI 栏和空检查器，与本次用户确认的产品界面冲突。 前置 PLAN-044，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-studio/src/{studio_app,compositor,authoring}.rs 和 tests/plan028_minimal_ui.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-TOOLKIT-01 → docs/specs/product-only-context-toolkit.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。默认和清选状态检查可见控件及画布布局。
- V-02 → AC-02。选中 App、2D、3D 目标检查工具内容、切换、关闭及动作可达性。
- V-03 → AC-03。验证菜单、快捷键、弹窗和 Play，更新旧有常驻栏断言。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　默认与清选后只展示产品，无工具栏、AI、检查器和工具占位。
- AC-02 / work　仅选中有效组件才显示对应的就近工具，可按需展开属性或 AI，单次编辑只改目标。
- AC-03 / work　保留键盘及鼠标可达的全局命令，Esc 或点空白收起，Play 隐藏工具。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-045/auto-forge。

- [x] T-01 / work（PLAN-044 后）按 §5 修复第一条路径，V-01，AC-01。
- [x] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [x] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [x] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-TOOLKIT-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-045 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

2026-12-19 · stage: work · 以 c0bb7ba 真实点选为入口。

2026-12-19 · stage: work · T-01 至 T-04 实现和测试代码已写入，等待机器上并行的 auto-ui 和 lang-1385 验证结束。保持 executing，按用户要求先后提交实现，验证结果另记。

2026-12-19 · stage: work · PLAN-045 r1 · outcome: pass · T-01 至 T-04，AC-01 至 AC-04。codex/forge-043-047，§8 工作树，基线 7b3742d 与上项提交。实现和此记录同一提交。独立复审和主线合入待后续安排。

实现 9ae7578。按顺序提交，045、046 的合并验证证据在 D:/autostack/plan-artifacts/plan-046/auto-forge。首次统一准备因机器上有 auto-ui 和 auto-lang 验证而等待，18:20 获得窗口。p46a 的字面量和 t46b 的旧选择、越界 AI 夹具、脚本移动及全屏分位数问题均已修复。更新 010 以目标标题行做像素比较，同时保留前后哈希和落盘检查。016 保留拒绝越界提案，正常确认只包含选中的修改。017 断言单步物理位移及松键。离屏检查额外发现无定位点时工具尺寸为零，现已修复。045 实测 3D 点击及像素变化，App 检查真实控件边界、关闭与业务事件计数。截图见同目录 screenshots 下 app、2d 和 3d 的 default 与 toolkit。未运行外部模型、手动输入法或交互式验收。

采用 Cargo test 增量 profile 并以 --locked --offline --no-run 预编译下列目标，耗时 62.4359237 秒。逐例 --exact --test-threads=1，55 项通过，执行总计 58.18283 秒。独立进程计时含启动、夹具和清理，不另拆清理时间。证据为 PLAN-046 共享验证目录内 p46c.log、t45c.json。

| 验证目标 | 执行 | 排除 | 发现（秒） | 含发现的总耗时（秒） |
|---|---|---|---|---|
| forge_studio | 7 | 3 | 0.27525 | 2.8656 |
| plan045_product_only | 3 | 0 | 0.28167 | 6.34098 |
| plan045_toolkit_scope | 3 | 0 | 0.11183 | 0.32339 |
| plan043_ai_scope | 2 | 0 | 0.10464 | 0.2316 |
| plan002_agent | 7 | 1 | 0.12091 | 1.25255 |
| plan044_component_pick | 1 | 0 | 0.28344 | 1.21251 |
| plan010_studio | 5 | 0 | 0.07367 | 4.39522 |
| plan016_authoring_ui | 4 | 0 | 0.33814 | 4.57142 |
| plan017_viewports | 4 | 0 | 0.08708 | 7.52479 |
| plan018_workbench_ui | 4 | 0 | 0.07405 | 8.00765 |
| plan020_window_routing | 4 | 0 | 0.07153 | 8.00367 |
| plan023_creator_panels | 5 | 0 | 0.06948 | 4.35302 |
| plan026_real_e2e_polish | 2 | 1 | 0.07637 | 1.7973 |
| plan027_autoui_theme | 1 | 2 | 0.07671 | 1.42921 |
| plan028_minimal_ui | 3 | 0 | 0.08382 | 5.86237 |

新增及重点用例计时

- forge_studio / compositor::plan044_window_input::focus_and_scroll_are_surface_local　0.06289 秒
- forge_studio / compositor::plan044_window_input::ime_commits_once_and_ignores_unfocused_input　0.0628 秒
- forge_studio / compositor::plan044_window_input::named_keys_reach_the_actual_game_input_map　0.07849 秒
- forge_studio / compositor::plan045_toolkit_input::scrolling_a_selected_component_out_of_view_dismisses_its_toolkit　1.4853 秒
- forge_studio / compositor::plan045_toolkit_input::secondary_click_and_command_shortcuts_ignore_play_and_modal_input　0.76503 秒
- forge_studio / product_pick::plan044_nested_scroll_clips_and_restores_siblings　0.07298 秒
- forge_studio / toolkit::plan045_flip_and_clamp_at_edges　0.06278 秒
- plan045_product_only / app_toolkit_does_not_reflow_or_invoke_the_button　1.40246 秒
- plan045_product_only / level_tools_are_contextual　2.66026 秒
- plan045_product_only / sprite_tools_are_contextual　1.99653 秒
- plan045_toolkit_scope / plan045_collection_preserves_the_unselected_middle_sibling　0.0742 秒
- plan045_toolkit_scope / plan045_computed_text_is_readonly_and_model_edits_are_local　0.08035 秒
- plan045_toolkit_scope / plan045_generated_json_has_no_invented_license　0.05698 秒

### 2026-12-19 · 终审与回归

- stage: review · PLAN-045 r1 · 初审 needs_fix · 基线 d1ee055。问题与回放见[联合终审](../../reviews/043-047-final.md)。
- stage: review · review_scope: final · outcome: pass · 审批基线 7b3742d · reviewed_commit: `6613291e5f1255f9c4637f061412a7d832d6787b`。独立静态复核 fresh_delivery。T-01 至 T-04 及 AC-01 至 AC-04 全部通过，适用 SD-TOOLKIT-01。下一步核验主线合入与归档。
- stage: regress · outcome: pass · [批次清单、逐项耗时和限制](../../reports/043-047-regression.md)。同一联合批次共 259 项本地与 11 项真实模型通过，新增项最长 3.64538 秒。

### 2026-12-19 · 主线交付

- stage: merge · prepared · r1 的四项任务及四项验收已复核。主线基线 `6a0d035dc7898936be5374356ef518cfbad2ffe2`，受审版本 `6613291e5f1255f9c4637f061412a7d832d6787b`，其后只新增终审、回归与状态记录。
- landed · 主线变基前后提交不变，快进至 `c199153ee7f93d0cea8f56f3bd2fdda842790ccf`。canonical_verified · 对照受审版本校验代码与 14 份说明，包含 SD-TOOLKIT-01，无差异。
- archived · completed 4/4 · [交付报告](../../reports/043-047-delivery.md) · [路线图](../../strategy/roadmap.md) · 归档提交 `e42bde53d068daa5d8eadfc8364f90547ee0a4bd`。
- cleaned · outcome: pass · 2026-12-19 已推送远程 main。已删除合并分支，保留主工作树。复核 §8 暂存目录归属及链接后完成清理，确认路径不存在，已核销 FORGE-043-047-SCRATCH。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
