---
plan_id: PLAN-047
status: archived
delivery_status: completed
delivered_commit: c199153ee7f93d0cea8f56f3bd2fdda842790ccf
feature_name: 增量渲染、性能优化与模块拆分
author: [Codex]
created_at: 2026-12-19
updated_at: 2026-12-19
plan_revision: 1
current_step: 4
total_steps: 4
depends_on: [auto-forge/PLAN-046]
supersedes_spec_components: []
new_spec_components: [docs/specs/incremental-render-and-modules.md]
touched_goals: []
---

# PLAN-047 · 增量渲染、性能优化与模块拆分

## 0. 变更摘要

用户已批准按 043–047 顺序创建、更新路线图并实施。r1 的任务与验收以创建提交中的 §1–8 为准。

## 1. 目标

静止产品按需重绘，运行、动画和后台任务继续更新，关闭的工具不反复扫描资源。 计时器使用真实经过时间，持久化按变更及低频检查点执行，退出保存。 拆分 Studio 产品、工具或事件模块，补齐跨计划回归和文档。

## 2. 架构方案

保留普通 Node 源、ACE/AGE 与 Iced 合成架构。产品行为由产品层接收，编辑器按用户意图介入。沿用现有 SDK 和 Player 依赖边界。

## 3. 技术栈

Windows x86_64，Rust 2021，Cargo dev/test 增量构建。只修改 auto-forge，auto-lang 与 auto-ui 作为只读路径依赖。

## 4. 需求分析与背景调查

参见[路线图 §第六波](../../strategy/roadmap.md)、[交互模型 §2–4](../../design/interaction-model.md)、[架构 §2–4](../../design/architecture.md)、[既有规范一](../../specs/desktop-studio-shell.md)及[既有规范二](../../specs/desktop-app-timers-and-showcase.md)。基线 6a0d035。即使未使用工具也反复扫描资产并同步 UI，计时器每帧写盘，Studio 单文件超过九千行。 前置 PLAN-046，五项在同一专用分支逐项提交，后项承接前项提交，避免并发改同一模块。

## 5. 详细设计

入口在 crates/forge-studio/src/{compositor,studio_app,workbench}.rs、forge-runtime/src/app_data.rs。补齐下述显式条件，保持已有工程读取、脚本和正常交互路径兼容。变更旧默认布局的断言以新用户意图为准。

### 规范增量

SD-PERF-01 → docs/specs/incremental-render-and-modules.md（新增，AC-01 至 AC-03）。原行为见 §4，目标行为见 §1。分开更新路线图、计划索引及受影响的旧规范说明，保留归档历史。

## 6. 测试设计

- V-01 → AC-01。验证空闲与动态场景，未变更资产重复同步不再重算哈希。
- V-02 → AC-02。验证相同秒内连续 tick 不连续写盘，暂停、完成和长帧计时正确。
- V-03 → AC-03。检查模块职责，运行受影响用例与格式、依赖核对，记录实测边界。

先用 cargo test --locked --offline --no-run 指定受影响的包和目标准备，再运行对应测试二进制 --test-threads=1，新增用例单项计时不超过 10 秒。构建与运行分开，真实平台、GPU、工具链或未执行项分别报告。补充 cargo fmt -- --check 和 git diff --check。

## 7. 验收标准

- AC-01 / work　静止产品按需重绘，运行、动画和后台任务继续更新，关闭的工具不反复扫描资源。
- AC-02 / work　计时器使用真实经过时间，持久化按变更及低频检查点执行，退出保存。
- AC-03 / work　拆分 Studio 产品、工具或事件模块，补齐跨计划回归和文档。
- AC-04 / work　执行 §6 的定向验证、记录证据及限制。独立复审及主线合入为后续阶段。

## 8. 执行步骤

唯一实施工作树 D:/autostack/auto-forge，分支 codex/forge-043-047。材料目录 D:/autostack/plan-artifacts/plan-047/auto-forge。

- [x] T-01 / work（PLAN-046 后）按 §5 修复第一条路径，V-01，AC-01。
- [x] T-02 / work（T-01 同组）落实第二条路径，V-02，AC-02。
- [x] T-03 / work（T-01 同组）落实第三条路径，V-03，AC-03。
- [x] T-04 / work（T-01 至 T-03 后）核对实现、验收与 SD-PERF-01 增量，AC-04。

## 9. 复审记录

2026-12-19 · stage: new · PLAN-047 r1 · outcome: pass · next: work。用户已授权。产品验收待实施。

2026-12-19 · stage: work · 从 073777b 进入最后一项，使用同一工作树。

2026-12-19 · stage: work · PLAN-047 r1 · outcome: pass · T-01 至 T-04，AC-01 至 AC-04。codex/forge-043-047，§8 工作树，基线 7b3742d 与上项提交。实现和此记录同一提交。独立复审和主线合入待后续安排。

承接 073777b。首次启动统一验证前检查机器空闲，p47a 暴露子模块 column! 宏导入歧义，显式导入修复。p47b 与 early47 验证开发中版本，以下以最终版本为准。Studio 主文件由 9185 行降至 4469 行，相关职责移入产品、浮层、工具面板、文件保存与重绘模块。

静止 App 在 Create、Play 都进入等待。连续 60 次无消息处理不推进观察帧，输入草稿在工作台关开后保留。工作台隐藏时零次构建，打开后 16 次同步只分别构建一次文件、资产列表。同名等长资源替换后摘要更新，既有授权依据保持不变。Studio 和 Player 按真实时间累计，测试覆盖 60 次连续 tick、5 秒检查点、退出和 7198.5 秒长帧。16 个 047 新用例最长 0.94632 秒。

独立程序通过 cargo build --locked --offline -p forge-studio -p forge-player 预建（apps47.log，7.872 秒）。集成另跑 i47c.json 共 10/10，68.39786 秒。显式设置已建 ACE_TEXT_RUNTIME_LIB。014 覆盖 AC 与 A2R 冷运行及 AV 对照，025 与 042 检查 GLB 和 3D 通关，034、037、038、036 验证 App 持久化、中文路径、分辨率与游戏通关。集成用例为既有长链任务，超过 10 秒的 036、038、042 分别为 10.291、12.940 和 11.954 秒。见下表，排除数按独立集成组计算，部分已由定向组覆盖。

| 集成目标 | 执行 | 排除 | 发现（秒） | 含发现总计（秒） |
|---|---|---|---|---|
| 034 | 1 | 1 | 0.07173 | 5.88117 |
| 037 | 1 | 1 | 0.05938 | 7.31834 |
| 038 | 1 | 1 | 0.06658 | 13.00680 |
| 036 | 1 | 1 | 0.07137 | 10.36246 |
| 014 | 4 | 0 | 0.06894 | 15.99970 |
| 025 | 1 | 0 | 0.01134 | 3.78406 |
| 042 | 1 | 0 | 0.08362 | 12.03782 |

截图复核中发现 037 示例的筛选说明颜色过暗，仅将示例文本样式改成 text-muted-foreground。p47d.log 增量准备 18.051 秒，t47d.json 该目标 2/2 复测通过，6.170 秒，未重复计入总数。截图在 §8 目录 screenshots/。cargo fmt -- --check、git diff --check、cargo tree --offline --locked --edges normal -p forge-player（dependencies47.log）通过。Player 依赖图没有其他 forge-* 包。未运行全工作区测试、真实远程模型、人工系统输入法或桌面功耗测量。

采用 Cargo test 增量 profile 并以 --locked --offline --no-run 预编译下列目标，耗时 45.4433451 秒。逐例 --exact --test-threads=1，110 项通过，执行总计 89.96563 秒。独立进程计时含启动、夹具和清理，不另拆清理时间。证据为 §8 目录内 p47c.log、final47c.json。

| 验证目标 | 执行 | 排除 | 发现（秒） | 含发现的总耗时（秒） |
|---|---|---|---|---|
| forge_studio | 16 | 0 | 0.07207 | 3.70445 |
| plan045_product_only | 4 | 0 | 0.07585 | 6.91614 |
| plan045_toolkit_scope | 3 | 0 | 0.00956 | 0.24329 |
| plan043_ai_scope | 2 | 0 | 0.00733 | 0.13741 |
| plan002_agent | 7 | 1 | 0.00776 | 1.09313 |
| plan044_component_pick | 1 | 0 | 0.08021 | 1.11034 |
| plan010_studio | 5 | 0 | 0.0112 | 3.98298 |
| plan016_authoring_ui | 4 | 0 | 0.06837 | 4.08115 |
| plan017_viewports | 4 | 0 | 0.07219 | 6.52394 |
| plan018_workbench_ui | 4 | 0 | 0.06885 | 7.50493 |
| plan020_window_routing | 4 | 0 | 0.07284 | 6.4363 |
| plan023_creator_panels | 5 | 0 | 0.0661 | 3.06717 |
| plan026_real_e2e_polish | 2 | 1 | 0.07607 | 1.33014 |
| plan027_autoui_theme | 1 | 2 | 0.07143 | 1.15753 |
| plan028_minimal_ui | 3 | 0 | 0.06766 | 4.91013 |
| forge-player | 12 | 2 | 0.01146 | 0.09472 |
| forge_runtime | 8 | 16 | 0.01244 | 0.09798 |
| forge_outputs | 2 | 3 | 0.00954 | 0.13415 |
| plan039_3d_physics_and_camera | 2 | 0 | 0.0708 | 2.95801 |
| plan040_3d_gameplay_and_studio | 2 | 0 | 0.07228 | 3.18785 |
| plan038_windows_acceptance | 1 | 1 | 0.07202 | 2.32698 |
| plan024_gizmos_and_editor | 4 | 0 | 0.071 | 7.06173 |
| plan025_gltf_3d_assets | 2 | 0 | 0.07162 | 3.10486 |
| plan029_tilemap_and_play_loop | 1 | 2 | 0.07634 | 2.30105 |
| plan030_sprite_anim | 1 | 2 | 0.07277 | 1.92963 |
| plan031_character_gear | 1 | 2 | 0.07464 | 2.05818 |
| plan032_skeleton_skinning | 1 | 2 | 0.08764 | 2.10059 |
| plan033_fx_and_debug | 2 | 1 | 0.08524 | 6.53939 |
| plan034_app_controls_persistence | 1 | 1 | 0.06597 | 1.82554 |
| plan036_torchkeep_2d_showcase | 1 | 1 | 0.0747 | 0.15353 |
| plan037_focusflow_app_showcase | 1 | 1 | 0.07914 | 0.15782 |
| plan043_ai_ui | 2 | 0 | 0.02147 | 1.17634 |
| plan043_safe_edit | 1 | 0 | 0.01754 | 0.53904 |

新增及重点用例计时

- forge_studio / compositor::plan044_window_input::focus_and_scroll_are_surface_local　0.06278 秒
- forge_studio / compositor::plan044_window_input::ime_commits_once_and_ignores_unfocused_input　0.07789 秒
- forge_studio / compositor::plan044_window_input::named_keys_reach_the_actual_game_input_map　0.06322 秒
- forge_studio / compositor::plan045_toolkit_input::scrolling_a_selected_component_out_of_view_dismisses_its_toolkit　0.98246 秒
- forge_studio / compositor::plan045_toolkit_input::secondary_click_and_command_shortcuts_ignore_play_and_modal_input　0.74363 秒
- forge_studio / compositor::redraw::tests::plan047_preview_and_caret_use_deadlines_and_jobs_poll_without_drawing　0.07311 秒
- forge_studio / compositor::redraw::tests::plan047_static_product_sleeps_until_input_and_renders_follow_up_once　0.74362 秒
- forge_studio / compositor::redraw::tests::plan047_timer_survives_a_long_frame_and_excludes_paused_time　0.07001 秒
- forge_studio / export_modal::tests::plan043_export_preserves_declared_license_and_excludes_unrelated_files　0.12665 秒
- forge_studio / jobs::tests::plan043_late_cancel_keeps_the_commit_result　0.06256 秒
- forge_studio / launcher::plan046_keep_explicit_title_without_the_prompt　0.06327 秒
- forge_studio / product_pick::plan044_nested_scroll_clips_and_restores_siblings　0.06345 秒
- forge_studio / toolkit::plan045_flip_and_clamp_at_edges　0.07618 秒
- forge_studio / workbench::tests::plan047_asset_cache_tracks_generations_and_direct_tool_writes　0.12592 秒
- forge_studio / workbench::tests::plan047_hidden_workbench_defers_refresh_and_preserves_drafts　0.15888 秒
- forge_studio / workbench::tests::plan047_project_switch_isolates_equal_ids_and_revisions　0.13859 秒
- plan045_product_only / plan047_idle_frames_and_input_drafts_do_not_refresh_the_whole_workspace　0.94632 秒
- forge-player / app_timer::tests::plan047_long_frame_pause_and_finish_once　0.01963 秒
- forge-player / app_timer::tests::plan047_stale_or_invalid_data_cannot_be_overwritten_on_exit　0.01019 秒
- forge-player / app_timer::tests::plan047_ticks_coalesce_and_exit_flushes_partial_interval　0.01129 秒
- forge-player / gameplay3d_cold::play3d_clock::tests::plan046_clock_keeps_fraction_and_buffers_one_jump　0.00411 秒
- forge-player / gameplay3d_cold::replay_tests::plan046_fall_uses_checkpoint_and_restart_uses_original_spawn　0.00434 秒
- forge-player / gameplay3d_cold::replay_tests::plan046_same_replay_at_different_refresh_rates　0.00516 秒
- forge-player / runtime_ui::plan046_player::plan046_false_if_renders_else_and_live_text　0.00464 秒
- forge-player / runtime_ui::plan046_player::plan046_replay_f3_and_restart_are_edge_triggered　0.00437 秒
- forge-player / runtime_ui::plan046_player::plan046_scene_debug_requires_opt_in　0.00469 秒
- forge-player / runtime_ui::plan047_player::plan047_verify_and_smoke_share_actions_and_tick_secs　0.00678 秒
- forge-player / runtime_ui::plan047_player::plan047_widget_prioritizes_animation_timer_and_focused_caret　0.00405 秒
- forge-player / runtime_ui::plan047_player::plan047_widget_sleeps_until_input_and_native_dispatch_redraws_once　0.00391 秒
- forge_runtime / app_data::app_timer::tests::plan047_long_frame_pause_and_finish_once　0.03262 秒
- forge_runtime / app_data::app_timer::tests::plan047_stale_or_invalid_data_cannot_be_overwritten_on_exit　0.00993 秒
- forge_runtime / app_data::app_timer::tests::plan047_ticks_coalesce_and_exit_flushes_partial_interval　0.01298 秒
- forge_outputs / project_scene::tests::plan046_descriptor_round_trips_typed_scene_without_project_source　0.07528 秒
- forge_outputs / project_scene::tests::plan046_missing_or_corrupt_descriptor_is_rejected　0.04931 秒

### 2026-12-19 · 终审与回归

- stage: review · PLAN-047 r1 · 初审 needs_fix · 基线 d1ee055。问题与回放见[联合终审](../../reviews/043-047-final.md)。
- stage: review · review_scope: final · outcome: pass · 审批基线 7b3742d · reviewed_commit: `6613291e5f1255f9c4637f061412a7d832d6787b`。独立静态复核 fresh_delivery。T-01 至 T-04 及 AC-01 至 AC-04 全部通过，适用 SD-PERF-01。下一步核验主线合入与归档。
- stage: regress · outcome: pass · [批次清单、逐项耗时和限制](../../reports/043-047-regression.md)。同一联合批次共 259 项本地与 11 项真实模型通过，新增项最长 3.64538 秒。

### 2026-12-19 · 主线交付

- stage: merge · prepared · r1 的四项任务及四项验收已复核。主线基线 `6a0d035dc7898936be5374356ef518cfbad2ffe2`，受审版本 `6613291e5f1255f9c4637f061412a7d832d6787b`，其后只新增终审、回归与状态记录。
- landed · 主线变基前后提交不变，快进至 `c199153ee7f93d0cea8f56f3bd2fdda842790ccf`。canonical_verified · 对照受审版本校验代码与 14 份说明，包含 SD-PERF-01，无差异。
- archived · completed 4/4 · [交付报告](../../reports/043-047-delivery.md) · [路线图](../../strategy/roadmap.md) · 归档提交 `e42bde53d068daa5d8eadfc8364f90547ee0a4bd`。
- cleaned · outcome: pass · 2026-12-19 已推送远程 main。已删除合并分支，保留主工作树。复核 §8 暂存目录归属及链接后完成清理，确认路径不存在，已核销 FORGE-043-047-SCRATCH。

## 10. 待澄清事项

无待决的产品方向。未执行的验证必须保留明确标记。
