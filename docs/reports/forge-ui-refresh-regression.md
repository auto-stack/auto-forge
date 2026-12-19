# AutoForge 新版界面回归

2026-12-20 · [独立复审和交互检查](../reviews/forge-ui-refresh.md) · [截图对照](../design/forge-ui/README.md)

工作区 7 个包共枚举 66 个测试程序，64 个包含测试。按程序和完整测试名去重，**288 项通过，其中 277 项本地测试、11 项真实模型测试**。没有忽略或跳过的测试。三轮枚举的用例集合一致。相对 `eee8360` 新增 18 个执行项，最终一轮最慢 5.94384 秒。

| 批次 | 代码 | 结果与范围 |
| --- | --- | --- |
| fullB | `dfe6c8d` | 完整 288 项通过。含默认关闭的联网用例，另核对程序打印的 `LIVE LLM SMOKE PASS` 标记。 |
| localD | `b1d10a6` | 277 项本地测试全部复跑。调整范围为 3D 变换字段顺序、关卡控件尺寸、状态栏和对应断言、导出截图示例。 |
| EEditor、FEditor | 工作台增量 | 对折行、滚动、点击和诊断定位分别定向验证。 |
| localH | `cb27e95` | 工作台修正后再次构建，277 项本地测试全部通过。模型请求、提示与授权逻辑自 fullB 以来未变化，11 项沿用实模结果。 |

## 构建与复现

- Windows x86_64 MSVC，rustc 1.98.0。`Cargo.lock` 的 SHA-256 为 `937bd10a50653205a3ae3b2be8aadc6334487b2ae9b9594f0486a855d1b6505c`，`ac_text_runtime.lib` 为 `4235fa92b13f53bff33ae48b80156f00523c487532cf5e177e951a17ce493fd8`。
- Windows 进程优先级为 `BelowNormal`，单独使用 `D:/autostack/.cargo-targets/auto-forge`。设置 `CARGO_BUILD_JOBS=1`、`RAYON_NUM_THREADS=1`、`RUST_MIN_STACK=16777216`、`CARGO_INCREMENTAL=1` 并清空 `RUSTC_WRAPPER`。Cargo 依赖解析为离线锁定模式。实模走本机已获授权的服务，联网测试使用 `AUTOFORGE_RUN_LIVE_LLM_TEST=1` 和 `AUTOFORGE_LLM_TIMEOUT_SECS=300`。不记录凭据或模型回复。
- 先构建 Studio 和 Player。用下表中的 `cargo test --no-run` 命令读取各个可执行文件及其工作目录。逐个运行 `--list --format terse`，再用 `<完整名称> --exact --test-threads=1 --nocapture` 单项执行，要求退出码为零，恰好一项通过且无失败或忽略。图形测试使用 Windows 窗口和 GPU，独立程序需要 AC、A2R 工具链和文本运行库。
- A 批次构建暴露了面板子控件类型转换问题，已在 `dfe6c8d` 修复。C 批次因相邻 `auto-ui` 工作树更新中的 `world_art` 模块和 `set_season` 缺失而中止。上游文件就绪后以实际路径依赖重建 D 批次，未更改外部仓库或锁文件。两次失败均发生在运行测试前。
- 相邻工作树在验证期间有并发编辑。首轮观察到的 `auto-ui` 版本为 `a377e32`，`auto-lang` 为 `099771e`。最终构建期间观测到 `auto-lang` 更新至 `6de0a9a`。这些版本仅用于说明构建环境，无法标识未提交的路径依赖内容。

## 质量检查

- G 批次在链接 Windows 验收目标时遇到磁盘空间不足。清理本轮 Studio 测试程序的临时 PDB 符号后，按原参数重建 H 批次，完整枚举并逐项执行。没有缩小测试范围或更改编译选项。
- 工作台复审期间的 D-clippy 检查发现新增组件的列布局宏与 Rust 同名宏冲突。显式导入 Iced 宏后，F-clippy 对工作区全部目标执行严格检查并通过。外部路径依赖仍有上游警告，未修改其代码。
- F-docs 覆盖 6 个文档目标，均无可执行示例。F-tree 核对独立 Player 的普通依赖，未引入其他 Forge 工作区包、`ureq` 或 `auto-lang`。F-fmt 通过。
- 原生窗口交互使用应用实际窗口和合成输入，首轮耗时 23.37689 秒，D 轮耗时 9.26073 秒，H 轮耗时 20.48331 秒。旧有导出、截图和联网测试中仍有长用例，均保留完整流程。各轮时间受同机负载影响，不作为帧率基准。
- Chrome 本地对照页在 1440 × 860 和 390 × 860 下切换 8 类场景的全部状态，分别解码 34 张图片。原图链接与图片来源一致，无页面横向溢出或脚本错误。图库中的 26 张实拍与最终测试输出逐一比对一致。
- 最终受测代码提交为 `cb27e95cacf8880a834384652b360d4885975bea`，`crates` 目录对应的 Git 树为 `e679d98052547648400af50fab3a1abda790509b`。

## 预构建与执行计时

单项测试通过 libtest 的完整名称逐条执行，每个程序的工作目录取自本次构建返回的 manifest。单项时间从进程启动前计至进程退出，包含测试夹具、子进程和临时目录清理。清理没有单独计时。实模请求和本地用例并行，单项之和不代表总等待时间。

| 阶段 | 退出码或执行结果 | 秒 |
| --- | --- | ---: |
| A-hosts | 101 · `cargo build --locked --offline -p forge-studio -p forge-player` | 109.45024 |
| B-hosts | 0 · `cargo build --locked --offline -p forge-studio -p forge-player` | 25.29454 |
| B | 0 · `cargo test --workspace --locked --offline --no-run --message-format=json-render-diagnostics` | 260.89770 |
| B-discovery | 66 个程序，288 项，含 11 个实模用例 | 23.89717 |
| C-hosts | 101 · `cargo build --locked --offline -p forge-studio -p forge-player` | 29.42485 |
| fullB-execution | 288 / 288 通过，本地 277 项，实模 11 项 | 865.45419 |
| D-hosts | 0 · `cargo build --locked --offline -p forge-studio -p forge-player` | 223.32000 |
| D | 0 · `cargo test --workspace --locked --offline --no-run --message-format=json-render-diagnostics` | 899.65542 |
| D-discovery | 66 个程序，288 项，含 11 个实模用例 | 3.83975 |
| localD-execution | 277 / 277 通过，本地 277 项，实模 0 项 | 511.64859 |
| D-clippy | 101 · `cargo clippy --locked --offline --workspace --all-targets --keep-going --no-deps -j 1 -- -D warnings` | 83.68094 |
| E-editor | 0 · `cargo test --locked --offline -p forge-studio --no-run --test plan024_gizmos_and_editor --message-format=json-render-diagnostics` | 86.95049 |
| EEditor-execution | 1 / 1 通过，本地 1 项，实模 0 项 | 1.98164 |
| F-editor | 0 · `cargo test --locked --offline -p forge-studio --no-run --test plan023_creator_panels --message-format=json-render-diagnostics` | 24.41010 |
| FEditor-execution | 1 / 1 通过，本地 1 项，实模 0 项 | 1.25269 |
| F-clippy | 0 · `cargo clippy --locked --offline --workspace --all-targets --keep-going --no-deps -j 1 -- -D warnings` | 26.47551 |
| F-docs | 0 · `cargo test --locked --offline --workspace --doc -- --test-threads=1` | 2.80924 |
| F-tree | 0 · `cargo tree --locked --offline -p forge-player --prefix none --edges normal` | 0.64524 |
| F-fmt | 0 · `cargo fmt -- --check` | 1.70804 |
| G-hosts | 0 · `cargo build --locked --offline -p forge-studio -p forge-player` | 16.77727 |
| G | 101 · `cargo test --workspace --locked --offline --no-run --message-format=json-render-diagnostics` | 148.17803 |
| H-hosts | 0 · `cargo build --locked --offline -p forge-studio -p forge-player` | 1.88157 |
| H | 0 · `cargo test --workspace --locked --offline --no-run --message-format=json-render-diagnostics` | 128.08876 |
| H-discovery | 66 个程序，288 项，含 11 个实模用例 | 3.43824 |
| localH-execution | 277 / 277 通过，本地 277 项，实模 0 项 | 572.34453 |

## 逐项执行

下表每行均为最后一次有效通过的证据。程序列包括包名和测试目标，同名用例按程序分开计算。新增项按相对主线的测试函数名识别。

| 程序 | 用例 | 范围 | 批次 | 秒 |
| --- | --- | --- | --- | ---: |
| `forge-agent/plan002_agent` | `v_agent_model` | 真实模型 | fullB | 5.43256 |
| `forge-app/plan003_journey` | `v_journey_app` | 真实模型 | fullB | 5.41792 |
| `forge-app/plan003_journey` | `v_journey_notes` | 真实模型 | fullB | 117.45616 |
| `forge-app/plan003_journey` | `v_journey_village` | 真实模型 | fullB | 167.38394 |
| `forge-app/plan005_prototype` | `v_start_app` | 真实模型 | fullB | 146.65348 |
| `forge-app/plan005_prototype` | `v_start_game` | 真实模型 | fullB | 112.79628 |
| `forge-app/plan006_progressive` | `v_flow_app` | 真实模型 | fullB | 13.40528 |
| `forge-app/plan006_progressive` | `v_flow_ask` | 真实模型 | fullB | 44.41080 |
| `forge-app/plan007_world3d` | `v_world_edit` | 真实模型 | fullB | 16.59577 |
| `forge-app/plan007_world3d` | `v_world_enter` | 真实模型 | fullB | 43.89130 |
| `forge-studio/plan035_ai_pipeline` | `v_optional_live_llm_one_sentence_smoke` | 真实模型 | fullB | 191.99834 |
| `forge-player/forge-player` | `play_camera::play_orbit_and_zoom_use_logical_motion_and_bounded_distance` | 新增 | localH | 0.07771 |
| `forge-player/forge-player` | `runtime_ui::courtyard::tests::idle_only_samples_the_first_cell_of_a_starter_atlas` | 新增 | localH | 0.07862 |
| `forge-runtime/forge_runtime` | `play_camera::play_orbit_and_zoom_use_logical_motion_and_bounded_distance` | 新增 | localH | 0.00854 |
| `forge-runtime/forge_runtime` | `torchkeep::tests::starter_animation_addresses_individual_directional_cells` | 新增 | localH | 0.03478 |
| `forge-runtime/plan011_view3d_gpu` | `v_view3d_gizmo_preview_matches_rendered_pick_and_zoom` | 新增 | localH | 1.27825 |
| `forge-runtime/plan011_view3d_gpu` | `v_view3d_glb_respects_explicit_pickable_and_preserves_legacy_default` | 新增 | localH | 0.95308 |
| `forge-runtime/plan011_view3d_gpu` | `v_view3d_reload_keeps_navigation_until_authored_camera_changes` | 新增 | localH | 1.15496 |
| `forge-studio/forge_studio` | `canvas2d::courtyard::tests::idle_only_samples_the_first_cell_of_a_starter_atlas` | 新增 | localH | 0.09641 |
| `forge-studio/forge_studio` | `canvas2d::pick_follows_the_two_render_passes_even_when_ground_is_declared_last` | 新增 | localH | 0.07669 |
| `forge-studio/forge_studio` | `toolkit::tall_object_uses_a_free_side_before_covering_the_selection` | 新增 | localH | 0.06157 |
| `forge-studio/plan028_minimal_ui` | `launcher_cancel_preserves_effective_provider_until_save` | 新增 | localH | 5.94384 |
| `forge-studio/plan028_minimal_ui` | `offline_weather_preserves_template_lights_and_beacon_position` | 新增 | localH | 0.92407 |
| `forge-studio/plan028_minimal_ui` | `v_launcher_responsive_cards_and_creation` | 新增 | localH | 1.46635 |
| `forge-studio/plan045_product_only` | `app_timer_and_task_controls_fit_the_product_viewport` | 新增 | localH | 1.73522 |
| `forge-studio/plan045_product_only` | `floating_commands_and_workbench_stay_inside_small_and_large_windows` | 新增 | localH | 2.16036 |
| `forge-studio/visual_panels` | `compact_3d_level_tool_and_wrapped_commands_receive_pointer_clicks` | 新增 | localH | 1.68127 |
| `forge-studio/visual_panels` | `narrow_window_isolates_dialogs_and_restores_the_selected_component` | 新增 | localH | 1.05842 |
| `forge-studio/visual_picklist` | `open_product_select_owns_the_click_over_passive_text` | 新增 | localH | 1.75037 |
| `forge-agent/forge_agent` | `provider::plan043_unicode_errors_and_private_live_data` | 本地 | localH | 0.14995 |
| `forge-agent/forge_agent` | `provider::stream_deadline_accepts_only_bounded_seconds_and_preserves_provider_defaults` | 本地 | localH | 0.06129 |
| `forge-agent/plan002_agent` | `v_agent_cancel` | 本地 | localH | 0.31273 |
| `forge-agent/plan002_agent` | `v_agent_create` | 本地 | localH | 0.14665 |
| `forge-agent/plan002_agent` | `v_agent_policy` | 本地 | localH | 0.07033 |
| `forge-agent/plan002_agent` | `v_agent_recover` | 本地 | localH | 0.36688 |
| `forge-agent/plan002_agent` | `v_agent_replay` | 本地 | localH | 0.19141 |
| `forge-agent/plan002_agent` | `v_agent_scope` | 本地 | localH | 0.32737 |
| `forge-agent/plan002_agent` | `v_agent_stale` | 本地 | localH | 0.55220 |
| `forge-agent/plan043_ai_scope` | `distinct_jobs_and_exact_clarification_targets` | 本地 | localH | 0.14218 |
| `forge-agent/plan043_ai_scope` | `plan043_project_access_requires_a_real_empty_baseline_or_explicit_consent` | 本地 | localH | 0.05939 |
| `forge-agent/plan043_ai_scope` | `plan043_runtime_replacements_must_load_and_cannot_inherit_an_unrelated_license` | 本地 | localH | 0.04743 |
| `forge-agent/plan043_ai_scope` | `scoped_context_rejects_wrong_identity_unknown_targets_and_unrelated_edits` | 本地 | localH | 0.07556 |
| `forge-agent/plan045_toolkit_scope` | `plan045_collection_preserves_the_unselected_middle_sibling` | 本地 | localH | 0.13516 |
| `forge-agent/plan045_toolkit_scope` | `plan045_computed_text_is_readonly_and_model_edits_are_local` | 本地 | localH | 0.08767 |
| `forge-agent/plan045_toolkit_scope` | `plan045_generated_json_has_no_invented_license` | 本地 | localH | 0.05964 |
| `forge-app/plan001_app` | `v_project_mode` | 本地 | localH | 0.32077 |
| `forge-app/plan001_app` | `v_project_real_e2e` | 本地 | localH | 1.11681 |
| `forge-app/plan003_journey` | `v_journey_bad` | 本地 | localH | 0.90173 |
| `forge-app/plan003_journey` | `v_journey_export` | 本地 | localH | 0.78937 |
| `forge-app/plan003_journey` | `v_journey_game` | 本地 | localH | 2.11167 |
| `forge-app/plan003_journey` | `v_journey_product` | 本地 | localH | 0.18608 |
| `forge-app/plan003_journey` | `v_journey_undo` | 本地 | localH | 0.38876 |
| `forge-app/plan005_prototype` | `plan043_prototype_only_unchanged_assets_inherit_the_template_license` | 本地 | localH | 0.61704 |
| `forge-app/plan005_prototype` | `v_start_deny` | 本地 | localH | 0.54150 |
| `forge-app/plan005_prototype` | `v_start_stop` | 本地 | localH | 0.62305 |
| `forge-app/plan006_progressive` | `plan043_filter_slot_preserves_siblings_and_rejects_an_unrelated_owner` | 本地 | localH | 0.34274 |
| `forge-app/plan006_progressive` | `plan043_game_slot_can_add_members_to_its_own_component` | 本地 | localH | 0.31267 |
| `forge-app/plan006_progressive` | `plan043_slot_tokens_and_preferences_survive_undo_then_process_restart` | 本地 | localH | 0.50657 |
| `forge-app/plan006_progressive` | `v_flow_late` | 本地 | localH | 0.35251 |
| `forge-app/plan006_progressive` | `v_flow_mem` | 本地 | localH | 0.38298 |
| `forge-app/plan007_world3d` | `lighting_edit_only_authorizes_the_two_scene_model_fields` | 本地 | localH | 0.59928 |
| `forge-app/plan007_world3d` | `lighting_edit_rejects_invalid_bindings_before_provider_dispatch` | 本地 | localH | 0.13943 |
| `forge-app/plan007_world3d` | `v_world_fail` | 本地 | localH | 0.36054 |
| `forge-app/plan007_world3d` | `v_world_pick` | 本地 | localH | 0.13815 |
| `forge-app/plan009_unified` | `v_unify_export` | 本地 | localH | 0.87593 |
| `forge-app/plan009_unified` | `v_unify_live` | 本地 | localH | 0.52517 |
| `forge-app/plan009_unified` | `v_unify_reset` | 本地 | localH | 0.37809 |
| `forge-app/plan009_unified` | `v_unify_world3d` | 本地 | localH | 0.14752 |
| `forge-app/plan013_workbench` | `v_asset_workbench_import` | 本地 | localH | 1.12661 |
| `forge-app/plan013_workbench` | `v_multi_file_rename` | 本地 | localH | 0.63220 |
| `forge-app/plan013_workbench` | `v_scope_three_tiers` | 本地 | localH | 0.22730 |
| `forge-app/plan013_workbench` | `v_workbench_fault_undo` | 本地 | localH | 1.20666 |
| `forge-app/plan044_source_keys` | `duplicated_buttons_and_direct_properties_rewrite_only_the_selected_span` | 本地 | localH | 0.28436 |
| `forge-app/plan044_source_keys` | `opposite_conditional_branches_with_the_same_label_have_different_keys` | 本地 | localH | 0.09761 |
| `forge-app/plan044_source_keys` | `plain_and_styled_text_use_av_leaf_indices_and_dynamic_text_is_read_only` | 本地 | localH | 0.11948 |
| `forge-outputs/forge_outputs` | `project_scene::tests::plan046_descriptor_round_trips_typed_scene_without_project_source` | 本地 | localH | 0.13084 |
| `forge-outputs/forge_outputs` | `project_scene::tests::plan046_missing_or_corrupt_descriptor_is_rejected` | 本地 | localH | 0.06873 |
| `forge-outputs/forge_outputs` | `publish::tests::plan043_competing_publication_cannot_take_the_destination_lock` | 本地 | localH | 0.01142 |
| `forge-outputs/forge_outputs` | `publish::tests::plan043_legacy_packages_and_receipts_cannot_claim_existing_outputs` | 本地 | localH | 0.01395 |
| `forge-outputs/forge_outputs` | `publish::tests::plan043_only_the_same_publisher_can_update_a_same_named_product` | 本地 | localH | 0.11931 |
| `forge-outputs/forge_outputs` | `publish::tests::plan043_publish_checks_ownership_cancellation_and_player_data` | 本地 | localH | 0.02452 |
| `forge-outputs/forge_outputs` | `publish::tests::plan043_publish_rejects_unowned_and_protected_paths` | 本地 | localH | 0.01292 |
| `forge-outputs/plan004_output` | `v_output_a2r` | 本地 | localH | 3.62169 |
| `forge-outputs/plan004_output` | `v_output_ac` | 本地 | localH | 2.18338 |
| `forge-outputs/plan004_output` | `v_output_clean` | 本地 | localH | 1.28225 |
| `forge-outputs/plan004_output` | `v_output_cold` | 本地 | localH | 1.71408 |
| `forge-outputs/plan004_output` | `v_output_fail` | 本地 | localH | 0.82276 |
| `forge-outputs/plan004_output` | `v_output_pending` | 本地 | localH | 1.27073 |
| `forge-outputs/plan004_output` | `v_output_stage` | 本地 | localH | 0.45781 |
| `forge-outputs/plan004_output` | `v_output_three` | 本地 | localH | 3.54090 |
| `forge-outputs/plan012_bundle` | `v_bundle_a2r_exe` | 本地 | localH | 5.03288 |
| `forge-outputs/plan012_bundle` | `v_bundle_ac_exe` | 本地 | localH | 4.62049 |
| `forge-outputs/plan012_bundle` | `v_bundle_cold_isolated` | 本地 | localH | 3.57813 |
| `forge-outputs/plan012_bundle` | `v_bundle_gate_fault` | 本地 | localH | 2.10952 |
| `forge-outputs/plan014_3d_outputs` | `v_out3d_a2r` | 本地 | localH | 3.31380 |
| `forge-outputs/plan014_3d_outputs` | `v_out3d_ac` | 本地 | localH | 2.74246 |
| `forge-outputs/plan014_3d_outputs` | `v_out3d_three_parity` | 本地 | localH | 8.43778 |
| `forge-outputs/plan014_3d_outputs` | `v_telemetry_report` | 本地 | localH | 2.08485 |
| `forge-outputs/plan019_windowed_player` | `v_player_windowed_scene3d_smoke` | 本地 | localH | 7.85410 |
| `forge-outputs/plan019_windowed_player` | `v_player_windowed_topdown_smoke` | 本地 | localH | 9.27093 |
| `forge-outputs/plan019_windowed_player` | `v_player_windowed_widget_smoke` | 本地 | localH | 3.45897 |
| `forge-outputs/plan022_player_rich` | `v_player_scene3d_send_and_camera_diff` | 本地 | localH | 7.50815 |
| `forge-outputs/plan025_gltf_player` | `v_gltf_standalone_bundle_export_and_cold_player_render` | 本地 | localH | 3.16743 |
| `forge-player/forge-player` | `app_timer::tests::plan047_app_startup_validates_data_before_seeding_or_saving` | 本地 | localH | 0.12327 |
| `forge-player/forge-player` | `app_timer::tests::plan047_long_frame_pause_and_finish_once` | 本地 | localH | 0.09437 |
| `forge-player/forge-player` | `app_timer::tests::plan047_stale_or_invalid_data_cannot_be_overwritten_on_exit` | 本地 | localH | 0.07863 |
| `forge-player/forge-player` | `app_timer::tests::plan047_ticks_coalesce_and_exit_flushes_partial_interval` | 本地 | localH | 0.07749 |
| `forge-player/forge-player` | `gameplay3d_cold::play3d_clock::tests::plan046_clock_keeps_fraction_and_buffers_one_jump` | 本地 | localH | 0.07790 |
| `forge-player/forge-player` | `gameplay3d_cold::replay_tests::plan046_fall_uses_checkpoint_and_restart_uses_original_spawn` | 本地 | localH | 0.07924 |
| `forge-player/forge-player` | `gameplay3d_cold::replay_tests::plan046_held_jump_stays_grounded_after_landing_until_a_new_press` | 本地 | localH | 0.07760 |
| `forge-player/forge-player` | `gameplay3d_cold::replay_tests::plan046_same_replay_at_different_refresh_rates` | 本地 | localH | 0.07613 |
| `forge-player/forge-player` | `plan046_missing_declared_gameplay_does_not_become_a_static_scene` | 本地 | localH | 0.07636 |
| `forge-player/forge-player` | `plan047_verify_and_smoke_reject_invalid_app_data_without_actions` | 本地 | localH | 0.07735 |
| `forge-player/forge-player` | `runtime_ui::input::tests::plan044_named_and_rebound_keys_release_without_extra_press` | 本地 | localH | 0.07815 |
| `forge-player/forge-player` | `runtime_ui::input::tests::plan044_widget_ime_scroll_and_focus_events` | 本地 | localH | 0.07648 |
| `forge-player/forge-player` | `runtime_ui::plan046_player::plan046_false_if_renders_else_and_live_text` | 本地 | localH | 0.07857 |
| `forge-player/forge-player` | `runtime_ui::plan046_player::plan046_replay_f3_and_restart_are_edge_triggered` | 本地 | localH | 0.07594 |
| `forge-player/forge-player` | `runtime_ui::plan046_player::plan046_scene_debug_requires_opt_in` | 本地 | localH | 0.06268 |
| `forge-player/forge-player` | `runtime_ui::plan046_player::plan046_window_3d_uses_elapsed_time_and_six_step_limit` | 本地 | localH | 0.06091 |
| `forge-player/forge-player` | `runtime_ui::plan047_player::plan047_verify_and_smoke_share_actions_and_tick_secs` | 本地 | localH | 0.07820 |
| `forge-player/forge-player` | `runtime_ui::plan047_player::plan047_widget_prioritizes_animation_timer_and_focused_caret` | 本地 | localH | 0.06111 |
| `forge-player/forge-player` | `runtime_ui::plan047_player::plan047_widget_sleeps_until_input_and_native_dispatch_redraws_once` | 本地 | localH | 0.06168 |
| `forge-project/forge_project` | `store::tests::interrupted_undo_recovers_deleted_asset_and_history` | 本地 | localH | 0.32345 |
| `forge-project/plan001_project` | `v_project_auth` | 本地 | localH | 0.17435 |
| `forge-project/plan001_project` | `v_project_edit` | 本地 | localH | 0.31690 |
| `forge-project/plan001_project` | `v_project_fail` | 本地 | localH | 0.24670 |
| `forge-project/plan001_project` | `v_project_open` | 本地 | localH | 0.14313 |
| `forge-project/plan001_project` | `v_project_undo` | 本地 | localH | 0.30914 |
| `forge-project/plan043_data` | `invalid_candidate_and_interrupted_metadata_commit_leave_prior_state_recoverable` | 本地 | localH | 0.20853 |
| `forge-project/plan043_data` | `legacy_manifest_and_unmanaged_files_are_not_assigned_licenses` | 本地 | localH | 0.15092 |
| `forge-project/plan043_data` | `provenance_survives_reopen_undo_redo_and_source_package_roundtrip` | 本地 | localH | 0.22542 |
| `forge-project/plan043_data` | `source_history_preserves_runtime_data_and_independent_design_saves` | 本地 | localH | 0.17022 |
| `forge-runtime/forge_runtime` | `app_data::app_timer::tests::plan047_app_startup_validates_data_before_seeding_or_saving` | 本地 | localH | 0.05273 |
| `forge-runtime/forge_runtime` | `app_data::app_timer::tests::plan047_long_frame_pause_and_finish_once` | 本地 | localH | 0.03472 |
| `forge-runtime/forge_runtime` | `app_data::app_timer::tests::plan047_stale_or_invalid_data_cannot_be_overwritten_on_exit` | 本地 | localH | 0.01779 |
| `forge-runtime/forge_runtime` | `app_data::app_timer::tests::plan047_ticks_coalesce_and_exit_flushes_partial_interval` | 本地 | localH | 0.02167 |
| `forge-runtime/forge_runtime` | `app_data::tests::kv_list_crud_persist_and_reload_roundtrip` | 本地 | localH | 0.02371 |
| `forge-runtime/forge_runtime` | `app_data::tests::timers_search_tag_cycle_and_kv_inc_work` | 本地 | localH | 0.00897 |
| `forge-runtime/forge_runtime` | `character_gear::tests::gear_gen_paperdoll_compose_and_tint_produce_nonempty_frame` | 本地 | localH | 0.01981 |
| `forge-runtime/forge_runtime` | `character_gear::tests::seed_determinism_and_agp_item_registry_binding` | 本地 | localH | 0.01028 |
| `forge-runtime/forge_runtime` | `fx_input_audio::tests::audio_event_map_and_mock_engine_playback_succeed` | 本地 | localH | 0.03887 |
| `forge-runtime/forge_runtime` | `fx_input_audio::tests::fx_doc_particles_and_day_night_curve_work` | 本地 | localH | 0.01266 |
| `forge-runtime/forge_runtime` | `fx_input_audio::tests::input_map_rebind_and_state_roundtrip` | 本地 | localH | 0.01662 |
| `forge-runtime/forge_runtime` | `gameplay2d::tests::torchkeep_pickups_portal_unlock_damage_and_reset` | 本地 | localH | 0.00997 |
| `forge-runtime/forge_runtime` | `gameplay3d::tests::skybeacon_gameplay3d_pickups_checkpoint_damage_victory_and_reset` | 本地 | localH | 0.00962 |
| `forge-runtime/forge_runtime` | `language::tests::projects_extended_app_controls_and_metadata` | 本地 | localH | 0.18901 |
| `forge-runtime/forge_runtime` | `physics3d::play3d_clock::tests::plan046_clock_keeps_fraction_and_buffers_one_jump` | 本地 | localH | 0.00864 |
| `forge-runtime/forge_runtime` | `physics3d::replay_tests::plan046_fall_uses_checkpoint_and_restart_uses_original_spawn` | 本地 | localH | 0.00978 |
| `forge-runtime/forge_runtime` | `physics3d::replay_tests::plan046_held_jump_stays_grounded_after_landing_until_a_new_press` | 本地 | localH | 0.00876 |
| `forge-runtime/forge_runtime` | `physics3d::replay_tests::plan046_same_replay_at_different_refresh_rates` | 本地 | localH | 0.00940 |
| `forge-runtime/forge_runtime` | `physics3d::tests::play3d_world_ground_landing_and_jump_onto_platform` | 本地 | localH | 0.00780 |
| `forge-runtime/forge_runtime` | `physics3d::tests::play3d_world_wall_sliding_and_fall_respawn` | 本地 | localH | 0.00833 |
| `forge-runtime/forge_runtime` | `rig_skinning::tests::rig_hierarchy_ik_solvers_deformer_and_bake_work` | 本地 | localH | 0.03319 |
| `forge-runtime/forge_runtime` | `sprite_anim2d::tests::anim_doc_roundtrip_and_graph_sampling_with_mirror_and_notify` | 本地 | localH | 0.01202 |
| `forge-runtime/forge_runtime` | `sprite_anim2d::tests::deterministic_keyframe_synthesizer_produces_aligned_distinct_frames` | 本地 | localH | 0.01270 |
| `forge-runtime/forge_runtime` | `sprite_anim2d::tests::slash_keeps_the_last_blade_pixel_without_bleeding_into_the_next_frame` | 本地 | localH | 0.01778 |
| `forge-runtime/forge_runtime` | `tilemap2d::tests::blob47_autotile_updates_neighbor_masks_and_erases` | 本地 | localH | 0.01144 |
| `forge-runtime/forge_runtime` | `tilemap2d::tests::play2d_world_stops_player_cleanly_at_solid_wall` | 本地 | localH | 0.01762 |
| `forge-runtime/forge_runtime` | `view3d_gpu::plan044_projection_and_ray_round_trip_at_scaled_dpi` | 本地 | localH | 0.00762 |
| `forge-runtime/plan001_runtime` | `v_project_pick` | 本地 | localH | 0.76588 |
| `forge-runtime/plan001_runtime` | `v_project_real` | 本地 | localH | 0.97745 |
| `forge-runtime/plan008_live` | `v_live_app` | 本地 | localH | 0.79447 |
| `forge-runtime/plan008_live` | `v_live_fault` | 本地 | localH | 6.68504 |
| `forge-runtime/plan008_live` | `v_live_game` | 本地 | localH | 0.47862 |
| `forge-runtime/plan008_live` | `v_live_race` | 本地 | localH | 0.01214 |
| `forge-runtime/plan011_view3d_gpu` | `v_view3d_compile_render` | 本地 | localH | 1.22970 |
| `forge-runtime/plan011_view3d_gpu` | `v_view3d_edit_gpu_diff` | 本地 | localH | 1.15002 |
| `forge-runtime/plan011_view3d_gpu` | `v_view3d_fail_release` | 本地 | localH | 1.78945 |
| `forge-runtime/plan011_view3d_gpu` | `v_view3d_pick_sync` | 本地 | localH | 1.02874 |
| `forge-studio/forge_studio` | `compositor::plan044_window_input::focus_and_scroll_are_surface_local` | 本地 | localH | 0.07657 |
| `forge-studio/forge_studio` | `compositor::plan044_window_input::ime_commits_once_and_ignores_unfocused_input` | 本地 | localH | 0.07681 |
| `forge-studio/forge_studio` | `compositor::plan044_window_input::named_keys_reach_the_actual_game_input_map` | 本地 | localH | 0.07790 |
| `forge-studio/forge_studio` | `compositor::plan045_toolkit_input::plan044_ctrl_s_requires_the_visible_dirty_editor_to_own_focus` | 本地 | localH | 5.63429 |
| `forge-studio/forge_studio` | `compositor::plan045_toolkit_input::scrolling_a_selected_component_out_of_view_dismisses_its_toolkit` | 本地 | localH | 4.30985 |
| `forge-studio/forge_studio` | `compositor::plan045_toolkit_input::secondary_click_and_command_shortcuts_ignore_play_and_modal_input` | 本地 | localH | 0.82407 |
| `forge-studio/forge_studio` | `compositor::redraw::tests::plan047_preview_and_caret_use_deadlines_and_jobs_poll_without_drawing` | 本地 | localH | 0.07196 |
| `forge-studio/forge_studio` | `compositor::redraw::tests::plan047_static_product_sleeps_until_input_and_renders_follow_up_once` | 本地 | localH | 0.90995 |
| `forge-studio/forge_studio` | `compositor::redraw::tests::plan047_timer_survives_a_long_frame_and_excludes_paused_time` | 本地 | localH | 0.07116 |
| `forge-studio/forge_studio` | `compositor::window_tests::plan045_native_window_routes_product_toolkit_and_play_without_click_through` | 本地 | localH | 20.48331 |
| `forge-studio/forge_studio` | `export_modal::tests::plan043_export_preserves_declared_license_and_excludes_unrelated_files` | 本地 | localH | 0.14236 |
| `forge-studio/forge_studio` | `jobs::tests::plan043_late_cancel_keeps_the_commit_result` | 本地 | localH | 0.06194 |
| `forge-studio/forge_studio` | `launcher::plan046_keep_explicit_title_without_the_prompt` | 本地 | localH | 0.06076 |
| `forge-studio/forge_studio` | `product_pick::plan044_nested_scroll_clips_and_restores_siblings` | 本地 | localH | 0.06163 |
| `forge-studio/forge_studio` | `toolkit::plan045_flip_and_clamp_at_edges` | 本地 | localH | 0.06198 |
| `forge-studio/forge_studio` | `workbench::tests::plan044_hidden_editor_cannot_overwrite_a_changed_source_on_reopen` | 本地 | localH | 0.23698 |
| `forge-studio/forge_studio` | `workbench::tests::plan047_asset_cache_tracks_generations_and_direct_tool_writes` | 本地 | localH | 0.12287 |
| `forge-studio/forge_studio` | `workbench::tests::plan047_hidden_workbench_defers_refresh_and_preserves_drafts` | 本地 | localH | 0.17017 |
| `forge-studio/forge_studio` | `workbench::tests::plan047_project_switch_isolates_equal_ids_and_revisions` | 本地 | localH | 0.13984 |
| `forge-studio/forge_studio` | `workbench::tests::plan047_reload_discards_tool_digests_even_when_revision_is_identical` | 本地 | localH | 0.13942 |
| `forge-studio/plan010_studio` | `v_studio_edit_gpu` | 本地 | localH | 1.90781 |
| `forge-studio/plan010_studio` | `v_studio_fail_close` | 本地 | localH | 0.25041 |
| `forge-studio/plan010_studio` | `v_studio_modes` | 本地 | localH | 1.40539 |
| `forge-studio/plan010_studio` | `v_studio_smoke` | 本地 | localH | 1.18752 |
| `forge-studio/plan010_studio` | `v_studio_view3d_smoke` | 本地 | localH | 1.46619 |
| `forge-studio/plan015_launcher` | `v_launcher_create_app_2d_3d` | 本地 | localH | 11.43990 |
| `forge-studio/plan015_launcher` | `v_launcher_no_project_smoke` | 本地 | localH | 1.02338 |
| `forge-studio/plan015_launcher` | `v_launcher_recent_switch_release` | 本地 | localH | 3.12038 |
| `forge-studio/plan015_launcher` | `v_launcher_settings_isolation` | 本地 | localH | 2.14597 |
| `forge-studio/plan016_authoring_ui` | `v_ui_ai_bar_preview_accept` | 本地 | localH | 1.60554 |
| `forge-studio/plan016_authoring_ui` | `v_ui_editable_inspector_undo` | 本地 | localH | 1.54659 |
| `forge-studio/plan016_authoring_ui` | `v_ui_play_mode_keyboard_isolation` | 本地 | localH | 1.09104 |
| `forge-studio/plan016_authoring_ui` | `v_ui_scope_confirm_modal` | 本地 | localH | 1.37261 |
| `forge-studio/plan017_viewports` | `v_viewport_2d_canvas_pick_play` | 本地 | localH | 4.36146 |
| `forge-studio/plan017_viewports` | `v_viewport_3d_highlight_edit` | 本地 | localH | 2.61336 |
| `forge-studio/plan017_viewports` | `v_viewport_3d_orbit_zoom_pick` | 本地 | localH | 3.11123 |
| `forge-studio/plan017_viewports` | `v_viewport_resize_parity` | 本地 | localH | 4.19905 |
| `forge-studio/plan018_workbench_ui` | `v_ui_asset_import_swap_undo` | 本地 | localH | 3.32174 |
| `forge-studio/plan018_workbench_ui` | `v_ui_multifile_tree_rename` | 本地 | localH | 4.38032 |
| `forge-studio/plan018_workbench_ui` | `v_ui_workbench_error_surfaces` | 本地 | localH | 2.06482 |
| `forge-studio/plan018_workbench_ui` | `v_ui_workbench_play_hides_drawer` | 本地 | localH | 2.20503 |
| `forge-studio/plan019_export_ui` | `v_studio_one_click_bundle_ui` | 本地 | localH | 4.87364 |
| `forge-studio/plan020_window_routing` | `v_window_create_mode_clicks_product_and_alt_picks` | 本地 | localH | 1.25963 |
| `forge-studio/plan020_window_routing` | `v_window_edit_mode_picks_2d_and_3d` | 本地 | localH | 3.24115 |
| `forge-studio/plan020_window_routing` | `v_window_export_buttons_open_modal_with_backend` | 本地 | localH | 0.82380 |
| `forge-studio/plan020_window_routing` | `v_window_occluder_blocks_viewport_click` | 本地 | localH | 3.41849 |
| `forge-studio/plan021_async_launcher` | `v_async_ai_progress_and_cancel` | 本地 | localH | 0.77247 |
| `forge-studio/plan021_async_launcher` | `v_async_bundle_export_progress` | 本地 | localH | 1.96527 |
| `forge-studio/plan021_async_launcher` | `v_launcher_open_arbitrary_project` | 本地 | localH | 4.29286 |
| `forge-studio/plan021_async_launcher` | `v_launcher_trial_discard_and_accept` | 本地 | localH | 4.58577 |
| `forge-studio/plan022_rich_rendering` | `v_audio_ogg_wav_load_and_playback` | 本地 | localH | 1.48112 |
| `forge-studio/plan022_rich_rendering` | `v_rich_2d_sprite_and_generic_node_names` | 本地 | localH | 5.76316 |
| `forge-studio/plan022_rich_rendering` | `v_rich_widget_multi_controls_and_inputs` | 本地 | localH | 4.50125 |
| `forge-studio/plan023_creator_panels` | `hierarchy_tracks_exact_widget_keys_with_duplicate_labels` | 本地 | localH | 0.42638 |
| `forge-studio/plan023_creator_panels` | `v_ai_scope_selector_and_memory_manager` | 本地 | localH | 0.30951 |
| `forge-studio/plan023_creator_panels` | `v_hierarchy_selects_and_highlights_node` | 本地 | localH | 2.24310 |
| `forge-studio/plan023_creator_panels` | `v_native_dialog_browse_fills_inputs` | 本地 | localH | 1.12200 |
| `forge-studio/plan023_creator_panels` | `v_source_editor_save_diag_jump_and_undo` | 本地 | localH | 11.66584 |
| `forge-studio/plan024_gizmos_and_editor` | `v_2d_gizmo_drag_updates_source_and_undo` | 本地 | localH | 2.68104 |
| `forge-studio/plan024_gizmos_and_editor` | `v_3d_gizmo_axis_drag_updates_source_and_undo` | 本地 | localH | 4.45439 |
| `forge-studio/plan024_gizmos_and_editor` | `v_diagnostics_one_click_ai_fix_repairs_broken_source` | 本地 | localH | 0.41592 |
| `forge-studio/plan024_gizmos_and_editor` | `v_source_editor_syntax_highlight_and_line_gutter` | 本地 | localH | 1.09689 |
| `forge-studio/plan025_gltf_3d_assets` | `v_gltf_import_validates_rejects_corrupt_and_hot_reloads` | 本地 | localH | 3.44092 |
| `forge-studio/plan025_gltf_3d_assets` | `v_gltf_pbr_textured_render_pick_and_gizmo_edit` | 本地 | localH | 1.46229 |
| `forge-studio/plan026_real_e2e_polish` | `v_ai_provider_error_recovery_preserves_prompt_and_project` | 本地 | localH | 0.76761 |
| `forge-studio/plan026_real_e2e_polish` | `v_real_cli_binaries_e2e_app_2d_3d_export_and_cold_run` | 本地 | localH | 17.34485 |
| `forge-studio/plan026_real_e2e_polish` | `v_studio_shortcuts_ctrl_s_undo_and_layout_bounds_non_overlapping` | 本地 | localH | 1.17940 |
| `forge-studio/plan027_autoui_theme` | `v_product_autoui_style_classes_preview_and_cold_player_parity` | 本地 | localH | 3.80870 |
| `forge-studio/plan027_autoui_theme` | `v_real_multi_theme_screenshots_and_contrast` | 本地 | localH | 5.62773 |
| `forge-studio/plan027_autoui_theme` | `v_studio_theme_tokens_switch_and_persist` | 本地 | localH | 1.68228 |
| `forge-studio/plan028_minimal_ui` | `v_launcher_minimal_default_and_menu_modals` | 本地 | localH | 1.89266 |
| `forge-studio/plan028_minimal_ui` | `v_real_minimal_ui_screenshots` | 本地 | localH | 2.98898 |
| `forge-studio/plan028_minimal_ui` | `v_studio_minimal_default_and_menu_windows` | 本地 | localH | 1.02711 |
| `forge-studio/plan029_tilemap_and_play_loop` | `v_2d_play_loop_60fps_physics_collision_and_cold_player` | 本地 | localH | 6.65793 |
| `forge-studio/plan029_tilemap_and_play_loop` | `v_real_tilemap_studio_screenshots` | 本地 | localH | 7.02239 |
| `forge-studio/plan029_tilemap_and_play_loop` | `v_tileset_and_autotile_paint_undo_persist` | 本地 | localH | 1.81002 |
| `forge-studio/plan030_sprite_anim` | `v_ai_keyframe_gen_and_cold_player_anim_parity` | 本地 | localH | 5.73630 |
| `forge-studio/plan030_sprite_anim` | `v_real_sprite_anim_screenshots` | 本地 | localH | 5.53420 |
| `forge-studio/plan030_sprite_anim` | `v_sprite_anim_previewer_slice_speed_onion_and_persist` | 本地 | localH | 1.74386 |
| `forge-studio/plan031_character_gear` | `v_character_foundry_deterministic_seed_and_batch_npcs` | 本地 | localH | 2.64020 |
| `forge-studio/plan031_character_gear` | `v_real_character_and_wardrobe_screenshots` | 本地 | localH | 7.15235 |
| `forge-studio/plan031_character_gear` | `v_wardrobe_gear_gen_tint_stats_and_cold_player_parity` | 本地 | localH | 6.62058 |
| `forge-studio/plan032_skeleton_skinning` | `v_ik_solvers_keyframe_bake_and_cold_player_parity` | 本地 | localH | 6.52378 |
| `forge-studio/plan032_skeleton_skinning` | `v_real_rig_skinning_and_ik_screenshots` | 本地 | localH | 6.64420 |
| `forge-studio/plan032_skeleton_skinning` | `v_rig_hierarchy_bone_gizmo_and_weight_painting` | 本地 | localH | 1.95684 |
| `forge-studio/plan033_fx_and_debug` | `v_fx_and_lighting_studio_edits_and_persists` | 本地 | localH | 3.60758 |
| `forge-studio/plan033_fx_and_debug` | `v_inputmap_audio_rebind_and_play_sfx_with_debug_overlay` | 本地 | localH | 2.45932 |
| `forge-studio/plan033_fx_and_debug` | `v_standalone_bundle_cold_player_fx_and_debug_parity` | 本地 | localH | 5.68948 |
| `forge-studio/plan034_app_controls_persistence` | `v_cold_player_todo_app_crud_restart_persistence_and_screenshots` | 本地 | localH | 6.40330 |
| `forge-studio/plan034_app_controls_persistence` | `v_studio_todo_list_tabs_controls_and_persistence` | 本地 | localH | 1.41535 |
| `forge-studio/plan035_ai_pipeline` | `v_async_background_self_repair_recovers_first_attempt_compile_error` | 本地 | localH | 3.17061 |
| `forge-studio/plan035_ai_pipeline` | `v_chinese_one_sentence_launcher_app_and_2d_generation` | 本地 | localH | 4.56408 |
| `forge-studio/plan035_ai_pipeline` | `v_profile_aware_system_prompts_and_json_fences` | 本地 | localH | 0.07198 |
| `forge-studio/plan036_torchkeep_2d_showcase` | `v_torchkeep_e2e_prompt_studio_export_and_cold_victory` | 本地 | localH | 26.06758 |
| `forge-studio/plan036_torchkeep_2d_showcase` | `v_torchkeep_gameplay2d_rules_and_reset` | 本地 | localH | 0.07815 |
| `forge-studio/plan037_focusflow_app_showcase` | `v_app_data_timers_search_and_tag_ergonomics` | 本地 | localH | 0.15885 |
| `forge-studio/plan037_focusflow_app_showcase` | `v_focusflow_e2e_prompt_studio_export_and_restart_persistence` | 本地 | localH | 12.79441 |
| `forge-studio/plan038_windows_acceptance` | `v_launcher_trial_clean_summary_and_offline_retry_guidance` | 本地 | localH | 3.10653 |
| `forge-studio/plan038_windows_acceptance` | `v_windows_cjk_space_paths_shortcuts_multires_and_dual_showcase` | 本地 | localH | 16.49103 |
| `forge-studio/plan039_3d_physics_and_camera` | `v_play3d_physics_ground_jump_wall_and_fall_respawn` | 本地 | localH | 0.07762 |
| `forge-studio/plan039_3d_physics_and_camera` | `v_studio_3d_play_movement_camera_follow_and_edit_restore` | 本地 | localH | 3.52584 |
| `forge-studio/plan040_3d_gameplay_and_studio` | `v_gameplay3d_rules_pickups_checkpoint_damage_victory_and_reset` | 本地 | localH | 0.21609 |
| `forge-studio/plan040_3d_gameplay_and_studio` | `v_studio_3d_gameplay_modal_play_collect_victory_and_reset` | 本地 | localH | 6.36054 |
| `forge-studio/plan041_3d_ai_pipeline` | `v_3d_system_prompt_and_template_registry_compat` | 本地 | localH | 0.93196 |
| `forge-studio/plan041_3d_ai_pipeline` | `v_launcher_3d_chinese_prompt_repair_trial_and_ai_bar_hot_reload` | 本地 | localH | 23.06825 |
| `forge-studio/plan042_skybeacon_3d_showcase` | `v_skybeacon_3d_e2e_launcher_studio_cjk_export_and_cold_victory` | 本地 | localH | 29.87582 |
| `forge-studio/plan043_ai_ui` | `app_data_and_source_wait_for_reset_confirmation` | 本地 | localH | 1.95338 |
| `forge-studio/plan043_ai_ui` | `app_data_preview_and_checkpoint_follow_direct_accept` | 本地 | localH | 0.93141 |
| `forge-studio/plan043_ai_ui` | `late_launcher_cancel_does_not_clear_the_next_request` | 本地 | localH | 0.16181 |
| `forge-studio/plan043_ai_ui` | `offline_and_scope_checks_precede_provider_dispatch` | 本地 | localH | 0.24642 |
| `forge-studio/plan043_safe_edit` | `manual_save_preserves_draft_until_explicit_reset` | 本地 | localH | 0.48029 |
| `forge-studio/plan044_component_pick` | `real_layout_distinguishes_duplicate_buttons_and_blank_space` | 本地 | localH | 1.20090 |
| `forge-studio/plan045_product_only` | `app_toolkit_does_not_reflow_or_invoke_the_button` | 本地 | localH | 1.71013 |
| `forge-studio/plan045_product_only` | `level_tools_are_contextual` | 本地 | localH | 4.42669 |
| `forge-studio/plan045_product_only` | `plan047_idle_frames_and_input_drafts_do_not_refresh_the_whole_workspace` | 本地 | localH | 1.04549 |
| `forge-studio/plan045_product_only` | `plan047_invalid_app_data_blocks_only_app_startup_and_preserves_the_file` | 本地 | localH | 2.27314 |
| `forge-studio/plan045_product_only` | `sprite_tools_are_contextual` | 本地 | localH | 2.90898 |
| `forge-studio/plan045_transform` | `level_transform_requires_three_numbers_and_keeps_strings_unquoted_in_the_inspector` | 本地 | localH | 9.56554 |
| `forge-studio/plan045_transform` | `sprite_transform_preserves_invalid_draft_and_applies_only_the_selected_pair` | 本地 | localH | 5.57399 |
