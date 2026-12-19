# PLAN-043 至 PLAN-047 · 工作区全量回归

2026-12-19，受审提交 `6613291e5f1255f9c4637f061412a7d832d6787b`。见[独立终审](../reviews/043-047-final.md)。7 个包的 64 个测试程序共发现 **270 项**，去重后 **259 项本地和 11 项真实模型全部通过**。每项只计最终有效结果。独立文档测试 6 个目标均无示例。最后一轮本地运行共 376.76675 秒，包含测试发现和写入结果。构建另计。

- 与 `6a0d035dc7898936be5374356ef518cfbad2ffe2` 中的 Rust 测试函数名对比，新增 85 个名字，在不同程序中实际执行 93 项，全部不超过 10 秒。共享的物理与计时测试在运行库和独立 Player 分别执行。
- 每个测试作为独立进程串行执行。下表时间含启动、夹具、子进程、实际调用及清理。用例计时不含枚举和预构建。原有长用例保留原样，详见逐项清单。模型调用与本地回归可并行，不能相加推算总等待时间。
- 真实模型已获用户授权。每次按原测试发起请求，使用本机已有配置，035 设置 `AUTOFORGE_RUN_LIVE_LLM_TEST=1`。不保存密钥、模型回复或源项目快照。035 最后一次使用 `AUTOFORGE_LLM_TIMEOUT_SECS=300`。其他实模项使用入口默认时限。

## 复现条件

环境为 Windows x86_64 MSVC，rustc 1.98.0 (88d9e12ae)。Cargo.lock SHA-256 为 `937bd10a50653205a3ae3b2be8aadc6334487b2ae9b9594f0486a855d1b6505c`，ac_text_runtime.lib SHA-256 为 `4235fa92b13f53bff33ae48b80156f00523c487532cf5e177e951a17ce493fd8`。上游源指纹见终审。完整回归需真实 GPU、Windows 链接器、AC 与 A2R 编译环境，模型用例还需已配置且获授权的服务。

```powershell
$env:RUSTC_WRAPPER = ''
$env:CARGO_INCREMENTAL = '1'
$env:CARGO_BUILD_JOBS = '4'
$env:CARGO_TARGET_DIR = 'D:/autostack/.cargo-targets/auto-forge'
$env:CARGO_NET_OFFLINE = 'true'
$env:RUST_MIN_STACK = '16777216'
cargo test --workspace --locked --offline --no-run --message-format=json-render-diagnostics
cargo build --locked --offline -p forge-studio -p forge-player
cargo clippy --locked --offline --workspace --all-targets --keep-going --no-deps -j 2 -- -D warnings
cargo test --offline --locked --workspace --doc -- --test-threads=1
cargo tree --locked --offline -p forge-player --prefix none --edges normal
cargo fmt -- --check
git diff --check 6a0d035..6613291e5f1255f9c4637f061412a7d832d6787b
```

取预构建输出里 `profile.test` 为真的每个 executable，在其 manifest 所在目录运行 `--list --format terse`。逐项运行 `<exe> <完整名称> --exact --test-threads=1 --nocapture`，要求退出 0 且恰有一项通过。把下表 11 个模型用例从本地列表中逐项分出，在单独进程中执行。检查两组互斥且并集等于全量发现。Windows 上实模程序按字节复制到暂存目录，避免长请求锁住链接器输出。

测试运行环境设 `AUTOFORGE_NO_EXPLORER=1` 和 `ACE_TEXT_RUNTIME_LIB=D:/autostack/.cargo-targets/ac-runtime/runtime-release/ac_text_runtime.lib`。两个截图开关 `AUTOFORGE_SCREENSHOTS_DIR` 和 `AUTOFORGE_SAVE_SCREENSHOTS_DIR` 指向同一批次临时目录。离线选项限制 Cargo 取包，实模仍访问服务。预先准备独立 Player，测试内部的 AC、A2R 源转换、冷编译、链接、导出与进程验证计入原用例。

## 构建及辅助检查


| 步骤 | 退出码 | 秒 |
| --- | --- | --- |
| 最终全量预构建 | 0 | 51.49073 |
| Studio 与 Player | 0 | 3.52966 |
| Forge 全目标严格 Clippy | 0 | 10.78968 |
| 文档测试 | 0 | 3.09384 |
| Player 正常依赖 | 0 | 0.82336 |
| 格式检查 | 0 | 1.26357 |

工作区差异检查通过。Player 正常依赖树没有其他 Forge 包、ureq 或 AutoLang CLI。Clippy 检查本工作区的所有目标，上游 path 依赖仍有既存警告。

## 真实模型逐项结果

| 测试程序 | 用例 | 通过批次 | 秒 |
| --- | --- | --- | --- |
| `plan002_agent` | `v_agent_model` | liveF2 | 5.03169 |
| `plan003_journey` | `v_journey_app` | liveF2 | 5.57248 |
| `plan003_journey` | `v_journey_notes` | liveF2 | 101.93518 |
| `plan003_journey` | `v_journey_village` | liveF2 | 171.86047 |
| `plan005_prototype` | `v_start_app` | liveF1 | 158.23039 |
| `plan005_prototype` | `v_start_game` | liveF1 | 40.79311 |
| `plan006_progressive` | `v_flow_app` | liveF2 | 14.30380 |
| `plan006_progressive` | `v_flow_ask` | liveF2 | 104.38622 |
| `plan007_world3d` | `v_world_edit` | liveF1 | 16.37796 |
| `plan007_world3d` | `v_world_enter` | retry007F | 41.93753 |
| `plan035_ai_pipeline` | `v_optional_live_llm_one_sentence_smoke` | live035K | 206.14726 |

实模分批执行。F 批次为 `e03f87d` 锁文件下的真实执行，保留十项通过证据。它们的输入、授权、提示、服务和默认时限未改。之后修复无文本按钮的预览和动画裁剪，并新增可选总时限。全部本地项以最终代码重新运行，035 在最终代码上另跑，未重复请求其余十项。

## 失败与复跑记录

| 批次 | 预构建 | 通过/执行 | 独立批次秒 | 记录 |
| --- | --- | --- | --- | --- |
| legacyBefore | reviewBase | 32/34 | 58.52595 | 006 两项合法槽编辑被误拒 |
| repairsB | repairB | 65/65 | 37.11229 | 收窄编辑范围并恢复合法路径 |
| reviewLiveA | modelPrepA | 4/6 | 444.59145 | 007 灯光字段授权错误，035 网络读取超时 |
| reviewLiveB | modelPrepB | 5/5 | 416.04651 | 003 与 006 实模 |
| retry035 | modelPrepA | 1/1 | 86.19722 | 原入口较早一次有效通过，未拿来代替后续失败 |
| workspaceF | fullBaseF | 252/257 | 374.35854 | 按钮应用两项与默认隐藏 HUD 的三组截图失败 |
| liveF1 | fullBaseF | 3/4 | 335.91951 | 007 场景创建超时，灯光编辑已通过 |
| liveF2 | fullBaseF | 6/7 | 524.27215 | 035 超时 |
| retry007F | fullBaseF | 1/1 | 42.13304 | 007 单独重跑 |
| buttonGtests | buttonG | 4/4 | 1.46898 | 仅有按钮的工程不再误报文本错误 |
| playI | captureI | 3/3 | 16.86398 | 三组动画显示按需调试信息 |
| playI2 | captureI2 | 3/3 | 17.73259 | 还原独立 Player 默认无诊断状态 |
| playI3 | captureI3 | 3/3 | 16.79054 | 默认画面补角色区域像素对照 |
| retry035F | fullBaseF | 0/1 | 120.63318 | 035 仍在 120 秒超时 |
| live035J | fullBaseJ | 0/1 | 120.68164 | 035 在新构建上复现 120 秒超时 |
| workspaceJ | fullBaseJ | 258/258 | 372.50239 | 修复精灵跨帧残影后完整本地复跑 |
| deadlineK | streamK | 1/1 | 0.01915 | 解析有界总时限，验证入口默认值 |
| live035K | streamK | 1/1 | 206.59767 | 035 单独使用 300 秒完整响应时限 |
| workspaceK | fullBaseK | 259/259 | 376.76675 | 最终全量本地复跑 |

| 批次 | 测试程序 | 失败用例 | 秒 |
| --- | --- | --- | --- |
| legacyBefore | plan006_progressive | `v_flow_late` | 0.25753 |
| legacyBefore | plan006_progressive | `v_flow_mem` | 0.21631 |
| reviewLiveA | plan007_world3d | `v_world_edit` | 55.56678 |
| reviewLiveA | plan035_ai_pipeline | `v_optional_live_llm_one_sentence_smoke` | 120.20535 |
| workspaceF | plan043_ai_ui | `app_data_and_source_wait_for_reset_confirmation` | 0.08267 |
| workspaceF | plan043_ai_ui | `app_data_preview_and_checkpoint_follow_direct_accept` | 0.08014 |
| workspaceF | plan030_sprite_anim | `v_real_sprite_anim_screenshots` | 2.10470 |
| workspaceF | plan031_character_gear | `v_real_character_and_wardrobe_screenshots` | 2.45116 |
| workspaceF | plan032_skeleton_skinning | `v_real_rig_skinning_and_ik_screenshots` | 2.63695 |
| liveF1 | plan007_world3d | `v_world_enter` | 120.14396 |
| liveF2 | plan035_ai_pipeline | `v_optional_live_llm_one_sentence_smoke` | 120.18540 |
| retry035F | plan035_ai_pipeline | `v_optional_live_llm_one_sentence_smoke` | 120.20393 |
| live035J | plan035_ai_pipeline | `v_optional_live_llm_one_sentence_smoke` | 120.19435 |

超时发生于 HTTP 流式读取，Windows 错误 10060。035 仍检查真实回复、预览和生成的 widget。截图色彩采样阈值未调低。详细修复与证据映射见[终审](../reviews/043-047-final.md)。

| 先前准备或检查 | 退出码 | 整步秒 |
| --- | --- | --- |
| reviewBase | 0 | 95.45488 |
| modelPrepA | 0 | 70.19969 |
| modelPrepB | 0 | 79.01683 |
| repairA | 101 | 23.51772 |
| repairB | 0 | 19.34328 |
| fullBaseE | 101 | 44.14514 |
| fullBaseF | 0 | 131.97845 |
| reviewApps | 0 | 8.96605 |
| lintF | 101 | 32.93235 |
| lintG | 101 | 27.20442 |
| lintH | 0 | 9.48224 |
| buttonG | 0 | 28.13894 |
| captureI | 0 | 10.41856 |
| captureI2 | 0 | 6.32213 |
| captureI3 | 0 | 6.26423 |
| fullBaseJ | 0 | 63.83934 |
| appsJ | 0 | 5.86176 |
| streamK | 0 | 9.64088 |

机器已有其他仓库验证作业时先等待并复查，未终止外部进程。部分准备步骤包含等待，未启动编译的占用重查不计入用例。repairA 遇到正在运行的 Windows 测试程序锁，后续将实模副本单独运行。fullBaseE 因上游 ace-source-ast 新依赖与锁文件不符未完成，离线同步后恢复锁定构建。lintF、lintG 报出的工作区警告均已处理。

## 模块计时

实模单列。下表列出最终本地批次各程序的枚举时间与整步时间，整步已包含枚举和记录写入。

| 测试程序 | 通过 | 另跑实模 | 枚举秒 | 整步秒 |
| --- | --- | --- | --- | --- |
| `auto-forge` | 0 | 0 | 0.01144 | 0.01145 |
| `forge-player` | 19 | 0 | 0.08218 | 1.47098 |
| `forge_agent` | 2 | 0 | 0.00784 | 0.03600 |
| `forge_app` | 0 | 0 | 0.00544 | 0.00545 |
| `forge_outputs` | 7 | 0 | 0.00958 | 0.29214 |
| `forge_project` | 1 | 0 | 0.00810 | 0.08574 |
| `forge_runtime` | 27 | 0 | 0.01091 | 0.55060 |
| `forge_studio` | 20 | 0 | 0.08036 | 7.95918 |
| `plan001_app` | 2 | 0 | 0.00670 | 1.11391 |
| `plan001_project` | 5 | 0 | 0.00745 | 0.87423 |
| `plan001_runtime` | 2 | 0 | 0.01068 | 0.64388 |
| `plan002_agent` | 7 | 1 | 0.00777 | 1.11454 |
| `plan003_journey` | 5 | 3 | 0.00741 | 3.65647 |
| `plan004_output` | 8 | 0 | 0.00725 | 14.01419 |
| `plan005_prototype` | 3 | 2 | 0.00969 | 1.49991 |
| `plan006_progressive` | 5 | 2 | 0.00751 | 1.72370 |
| `plan007_world3d` | 4 | 2 | 0.00712 | 0.79523 |
| `plan008_live` | 4 | 0 | 0.00991 | 4.46684 |
| `plan009_unified` | 4 | 0 | 0.00777 | 1.83322 |
| `plan010_studio` | 5 | 0 | 0.01021 | 4.74263 |
| `plan011_view3d_gpu` | 4 | 0 | 0.07009 | 5.14542 |
| `plan012_bundle` | 4 | 0 | 0.00985 | 12.23877 |
| `plan013_workbench` | 4 | 0 | 0.00756 | 2.68524 |
| `plan014_3d_outputs` | 4 | 0 | 0.08082 | 16.58921 |
| `plan015_launcher` | 4 | 0 | 0.00854 | 11.82978 |
| `plan016_authoring_ui` | 4 | 0 | 0.08221 | 4.37362 |
| `plan017_viewports` | 4 | 0 | 0.07242 | 6.61351 |
| `plan018_workbench_ui` | 4 | 0 | 0.07399 | 8.41283 |
| `plan019_export_ui` | 1 | 0 | 0.07283 | 3.94007 |
| `plan019_windowed_player` | 3 | 0 | 0.00855 | 16.82666 |
| `plan020_window_routing` | 4 | 0 | 0.08284 | 6.69102 |
| `plan021_async_launcher` | 4 | 0 | 0.07236 | 6.69805 |
| `plan022_player_rich` | 1 | 0 | 0.00816 | 7.09299 |
| `plan022_rich_rendering` | 3 | 0 | 0.07896 | 8.09754 |
| `plan023_creator_panels` | 5 | 0 | 0.07236 | 3.27788 |
| `plan024_gizmos_and_editor` | 4 | 0 | 0.07403 | 7.13523 |
| `plan025_gltf_3d_assets` | 2 | 0 | 0.07105 | 2.72841 |
| `plan025_gltf_player` | 1 | 0 | 0.00751 | 2.78924 |
| `plan026_real_e2e_polish` | 3 | 0 | 0.07860 | 14.37722 |
| `plan027_autoui_theme` | 3 | 0 | 0.07050 | 8.13768 |
| `plan028_minimal_ui` | 3 | 0 | 0.07017 | 5.06167 |
| `plan029_tilemap_and_play_loop` | 3 | 0 | 0.07028 | 13.85066 |
| `plan030_sprite_anim` | 3 | 0 | 0.08506 | 14.47814 |
| `plan031_character_gear` | 3 | 0 | 0.08210 | 16.30138 |
| `plan032_skeleton_skinning` | 3 | 0 | 0.08366 | 15.58203 |
| `plan033_fx_and_debug` | 3 | 0 | 0.08167 | 11.15979 |
| `plan034_app_controls_persistence` | 2 | 0 | 0.07312 | 6.47467 |
| `plan035_ai_pipeline` | 3 | 1 | 0.07139 | 7.26421 |
| `plan036_torchkeep_2d_showcase` | 2 | 0 | 0.09133 | 12.95187 |
| `plan037_focusflow_app_showcase` | 2 | 0 | 0.07695 | 6.74471 |
| `plan038_windows_acceptance` | 2 | 0 | 0.08080 | 17.02627 |
| `plan039_3d_physics_and_camera` | 2 | 0 | 0.06992 | 3.42303 |
| `plan040_3d_gameplay_and_studio` | 2 | 0 | 0.06990 | 3.67364 |
| `plan041_3d_ai_pipeline` | 2 | 0 | 0.06942 | 7.29254 |
| `plan042_skybeacon_3d_showcase` | 1 | 0 | 0.08288 | 12.89449 |
| `plan043_ai_scope` | 4 | 0 | 0.00678 | 0.21756 |
| `plan043_ai_ui` | 4 | 0 | 0.01307 | 1.53971 |
| `plan043_data` | 4 | 0 | 0.00872 | 0.50141 |
| `plan043_safe_edit` | 1 | 0 | 0.01050 | 0.33613 |
| `plan044_component_pick` | 1 | 0 | 0.07742 | 1.13738 |
| `plan044_source_keys` | 3 | 0 | 0.01295 | 0.33515 |
| `plan045_product_only` | 5 | 0 | 0.07812 | 8.85963 |
| `plan045_toolkit_scope` | 3 | 0 | 0.01115 | 0.25402 |
| `plan045_transform` | 2 | 0 | 0.07049 | 6.80718 |

## 本地逐项计时

结果全部通过。既有用例超过 10 秒的共 4 项，标为“既有长项”。这些用例中的导出、冷运行、GPU 和子进程成本均已保留。

| 测试程序 | 完整名称 | 类型 | 秒 |
| --- | --- | --- | --- |
| `forge-player` | `app_timer::tests::plan047_app_startup_validates_data_before_seeding_or_saving` | 新增 | 0.09337 |
| `forge-player` | `app_timer::tests::plan047_long_frame_pause_and_finish_once` | 新增 | 0.09308 |
| `forge-player` | `app_timer::tests::plan047_stale_or_invalid_data_cannot_be_overwritten_on_exit` | 新增 | 0.07778 |
| `forge-player` | `app_timer::tests::plan047_ticks_coalesce_and_exit_flushes_partial_interval` | 新增 | 0.07806 |
| `forge-player` | `gameplay3d_cold::play3d_clock::tests::plan046_clock_keeps_fraction_and_buffers_one_jump` | 新增 | 0.06146 |
| `forge-player` | `gameplay3d_cold::replay_tests::plan046_fall_uses_checkpoint_and_restart_uses_original_spawn` | 新增 | 0.07634 |
| `forge-player` | `gameplay3d_cold::replay_tests::plan046_held_jump_stays_grounded_after_landing_until_a_new_press` | 新增 | 0.06354 |
| `forge-player` | `gameplay3d_cold::replay_tests::plan046_same_replay_at_different_refresh_rates` | 新增 | 0.06265 |
| `forge-player` | `plan046_missing_declared_gameplay_does_not_become_a_static_scene` | 新增 | 0.07670 |
| `forge-player` | `plan047_verify_and_smoke_reject_invalid_app_data_without_actions` | 新增 | 0.07822 |
| `forge-player` | `runtime_ui::input::tests::plan044_named_and_rebound_keys_release_without_extra_press` | 新增 | 0.07844 |
| `forge-player` | `runtime_ui::input::tests::plan044_widget_ime_scroll_and_focus_events` | 新增 | 0.07699 |
| `forge-player` | `runtime_ui::plan046_player::plan046_false_if_renders_else_and_live_text` | 新增 | 0.07779 |
| `forge-player` | `runtime_ui::plan046_player::plan046_replay_f3_and_restart_are_edge_triggered` | 新增 | 0.06287 |
| `forge-player` | `runtime_ui::plan046_player::plan046_scene_debug_requires_opt_in` | 新增 | 0.07580 |
| `forge-player` | `runtime_ui::plan046_player::plan046_window_3d_uses_elapsed_time_and_six_step_limit` | 新增 | 0.06223 |
| `forge-player` | `runtime_ui::plan047_player::plan047_verify_and_smoke_share_actions_and_tick_secs` | 新增 | 0.06173 |
| `forge-player` | `runtime_ui::plan047_player::plan047_widget_prioritizes_animation_timer_and_focused_caret` | 新增 | 0.06136 |
| `forge-player` | `runtime_ui::plan047_player::plan047_widget_sleeps_until_input_and_native_dispatch_redraws_once` | 新增 | 0.06345 |
| `forge_agent` | `provider::plan043_unicode_errors_and_private_live_data` | 新增 | 0.02241 |
| `forge_agent` | `provider::stream_deadline_accepts_only_bounded_seconds_and_preserves_provider_defaults` | 新增 | 0.00512 |
| `forge_outputs` | `project_scene::tests::plan046_descriptor_round_trips_typed_scene_without_project_source` | 新增 | 0.10133 |
| `forge_outputs` | `project_scene::tests::plan046_missing_or_corrupt_descriptor_is_rejected` | 新增 | 0.05326 |
| `forge_outputs` | `publish::tests::plan043_competing_publication_cannot_take_the_destination_lock` | 新增 | 0.00747 |
| `forge_outputs` | `publish::tests::plan043_legacy_packages_and_receipts_cannot_claim_existing_outputs` | 新增 | 0.00820 |
| `forge_outputs` | `publish::tests::plan043_only_the_same_publisher_can_update_a_same_named_product` | 新增 | 0.08826 |
| `forge_outputs` | `publish::tests::plan043_publish_checks_ownership_cancellation_and_player_data` | 新增 | 0.01459 |
| `forge_outputs` | `publish::tests::plan043_publish_rejects_unowned_and_protected_paths` | 新增 | 0.00722 |
| `forge_project` | `store::tests::interrupted_undo_recovers_deleted_asset_and_history` | 新增 | 0.07730 |
| `forge_runtime` | `app_data::app_timer::tests::plan047_app_startup_validates_data_before_seeding_or_saving` | 新增 | 0.12214 |
| `forge_runtime` | `app_data::app_timer::tests::plan047_long_frame_pause_and_finish_once` | 新增 | 0.03075 |
| `forge_runtime` | `app_data::app_timer::tests::plan047_stale_or_invalid_data_cannot_be_overwritten_on_exit` | 新增 | 0.01397 |
| `forge_runtime` | `app_data::app_timer::tests::plan047_ticks_coalesce_and_exit_flushes_partial_interval` | 新增 | 0.01444 |
| `forge_runtime` | `app_data::tests::kv_list_crud_persist_and_reload_roundtrip` | 既有 | 0.01170 |
| `forge_runtime` | `app_data::tests::timers_search_tag_cycle_and_kv_inc_work` | 既有 | 0.00552 |
| `forge_runtime` | `character_gear::tests::gear_gen_paperdoll_compose_and_tint_produce_nonempty_frame` | 既有 | 0.01255 |
| `forge_runtime` | `character_gear::tests::seed_determinism_and_agp_item_registry_binding` | 既有 | 0.00588 |
| `forge_runtime` | `fx_input_audio::tests::audio_event_map_and_mock_engine_playback_succeed` | 既有 | 0.01877 |
| `forge_runtime` | `fx_input_audio::tests::fx_doc_particles_and_day_night_curve_work` | 既有 | 0.00694 |
| `forge_runtime` | `fx_input_audio::tests::input_map_rebind_and_state_roundtrip` | 既有 | 0.00805 |
| `forge_runtime` | `gameplay2d::tests::torchkeep_pickups_portal_unlock_damage_and_reset` | 既有 | 0.00531 |
| `forge_runtime` | `gameplay3d::tests::skybeacon_gameplay3d_pickups_checkpoint_damage_victory_and_reset` | 既有 | 0.00659 |
| `forge_runtime` | `language::tests::projects_extended_app_controls_and_metadata` | 既有 | 0.11745 |
| `forge_runtime` | `physics3d::play3d_clock::tests::plan046_clock_keeps_fraction_and_buffers_one_jump` | 新增 | 0.00515 |
| `forge_runtime` | `physics3d::replay_tests::plan046_fall_uses_checkpoint_and_restart_uses_original_spawn` | 新增 | 0.00535 |
| `forge_runtime` | `physics3d::replay_tests::plan046_held_jump_stays_grounded_after_landing_until_a_new_press` | 新增 | 0.00514 |
| `forge_runtime` | `physics3d::replay_tests::plan046_same_replay_at_different_refresh_rates` | 新增 | 0.00746 |
| `forge_runtime` | `physics3d::tests::play3d_world_ground_landing_and_jump_onto_platform` | 既有 | 0.00556 |
| `forge_runtime` | `physics3d::tests::play3d_world_wall_sliding_and_fall_respawn` | 既有 | 0.00479 |
| `forge_runtime` | `rig_skinning::tests::rig_hierarchy_ik_solvers_deformer_and_bake_work` | 既有 | 0.06892 |
| `forge_runtime` | `sprite_anim2d::tests::anim_doc_roundtrip_and_graph_sampling_with_mirror_and_notify` | 既有 | 0.00791 |
| `forge_runtime` | `sprite_anim2d::tests::deterministic_keyframe_synthesizer_produces_aligned_distinct_frames` | 既有 | 0.00831 |
| `forge_runtime` | `sprite_anim2d::tests::slash_keeps_the_last_blade_pixel_without_bleeding_into_the_next_frame` | 新增 | 0.01116 |
| `forge_runtime` | `tilemap2d::tests::blob47_autotile_updates_neighbor_masks_and_erases` | 既有 | 0.00635 |
| `forge_runtime` | `tilemap2d::tests::play2d_world_stops_player_cleanly_at_solid_wall` | 既有 | 0.01146 |
| `forge_runtime` | `view3d_gpu::plan044_projection_and_ray_round_trip_at_scaled_dpi` | 新增 | 0.00495 |
| `forge_studio` | `compositor::plan044_window_input::focus_and_scroll_are_surface_local` | 新增 | 0.06108 |
| `forge_studio` | `compositor::plan044_window_input::ime_commits_once_and_ignores_unfocused_input` | 新增 | 0.06147 |
| `forge_studio` | `compositor::plan044_window_input::named_keys_reach_the_actual_game_input_map` | 新增 | 0.06218 |
| `forge_studio` | `compositor::plan045_toolkit_input::plan044_ctrl_s_requires_the_visible_dirty_editor_to_own_focus` | 新增 | 1.98262 |
| `forge_studio` | `compositor::plan045_toolkit_input::scrolling_a_selected_component_out_of_view_dismisses_its_toolkit` | 新增 | 0.88496 |
| `forge_studio` | `compositor::plan045_toolkit_input::secondary_click_and_command_shortcuts_ignore_play_and_modal_input` | 新增 | 0.79552 |
| `forge_studio` | `compositor::redraw::tests::plan047_preview_and_caret_use_deadlines_and_jobs_poll_without_drawing` | 新增 | 0.07549 |
| `forge_studio` | `compositor::redraw::tests::plan047_static_product_sleeps_until_input_and_renders_follow_up_once` | 新增 | 0.90634 |
| `forge_studio` | `compositor::redraw::tests::plan047_timer_survives_a_long_frame_and_excludes_paused_time` | 新增 | 0.06491 |
| `forge_studio` | `compositor::window_tests::plan045_native_window_routes_product_toolkit_and_play_without_click_through` | 新增 | 1.70594 |
| `forge_studio` | `export_modal::tests::plan043_export_preserves_declared_license_and_excludes_unrelated_files` | 新增 | 0.14706 |
| `forge_studio` | `jobs::tests::plan043_late_cancel_keeps_the_commit_result` | 新增 | 0.06350 |
| `forge_studio` | `launcher::plan046_keep_explicit_title_without_the_prompt` | 新增 | 0.06312 |
| `forge_studio` | `product_pick::plan044_nested_scroll_clips_and_restores_siblings` | 新增 | 0.06255 |
| `forge_studio` | `toolkit::plan045_flip_and_clamp_at_edges` | 新增 | 0.07604 |
| `forge_studio` | `workbench::tests::plan044_hidden_editor_cannot_overwrite_a_changed_source_on_reopen` | 新增 | 0.23463 |
| `forge_studio` | `workbench::tests::plan047_asset_cache_tracks_generations_and_direct_tool_writes` | 新增 | 0.12354 |
| `forge_studio` | `workbench::tests::plan047_hidden_workbench_defers_refresh_and_preserves_drafts` | 新增 | 0.17423 |
| `forge_studio` | `workbench::tests::plan047_project_switch_isolates_equal_ids_and_revisions` | 新增 | 0.16960 |
| `forge_studio` | `workbench::tests::plan047_reload_discards_tool_digests_even_when_revision_is_identical` | 新增 | 0.15745 |
| `plan001_app` | `v_project_mode` | 既有 | 0.09230 |
| `plan001_app` | `v_project_real_e2e` | 既有 | 1.01419 |
| `plan001_project` | `v_project_auth` | 既有 | 0.10545 |
| `plan001_project` | `v_project_edit` | 既有 | 0.21128 |
| `plan001_project` | `v_project_fail` | 既有 | 0.18259 |
| `plan001_project` | `v_project_open` | 既有 | 0.12177 |
| `plan001_project` | `v_project_undo` | 既有 | 0.24372 |
| `plan001_runtime` | `v_project_pick` | 既有 | 0.27593 |
| `plan001_runtime` | `v_project_real` | 既有 | 0.35645 |
| `plan002_agent` | `v_agent_cancel` | 既有 | 0.18816 |
| `plan002_agent` | `v_agent_create` | 既有 | 0.12461 |
| `plan002_agent` | `v_agent_policy` | 既有 | 0.06273 |
| `plan002_agent` | `v_agent_recover` | 既有 | 0.20416 |
| `plan002_agent` | `v_agent_replay` | 既有 | 0.13709 |
| `plan002_agent` | `v_agent_scope` | 既有 | 0.19454 |
| `plan002_agent` | `v_agent_stale` | 既有 | 0.19304 |
| `plan003_journey` | `v_journey_bad` | 既有 | 0.65789 |
| `plan003_journey` | `v_journey_export` | 既有 | 0.66593 |
| `plan003_journey` | `v_journey_game` | 既有 | 1.79711 |
| `plan003_journey` | `v_journey_product` | 既有 | 0.17365 |
| `plan003_journey` | `v_journey_undo` | 既有 | 0.35273 |
| `plan004_output` | `v_output_a2r` | 既有 | 3.16340 |
| `plan004_output` | `v_output_ac` | 既有 | 1.73005 |
| `plan004_output` | `v_output_clean` | 既有 | 1.06509 |
| `plan004_output` | `v_output_cold` | 既有 | 1.55780 |
| `plan004_output` | `v_output_fail` | 既有 | 0.81776 |
| `plan004_output` | `v_output_pending` | 既有 | 1.19122 |
| `plan004_output` | `v_output_stage` | 既有 | 0.45388 |
| `plan004_output` | `v_output_three` | 既有 | 4.02413 |
| `plan005_prototype` | `plan043_prototype_only_unchanged_assets_inherit_the_template_license` | 新增 | 0.41259 |
| `plan005_prototype` | `v_start_deny` | 既有 | 0.50699 |
| `plan005_prototype` | `v_start_stop` | 既有 | 0.56957 |
| `plan006_progressive` | `plan043_filter_slot_preserves_siblings_and_rejects_an_unrelated_owner` | 新增 | 0.22315 |
| `plan006_progressive` | `plan043_game_slot_can_add_members_to_its_own_component` | 新增 | 0.29640 |
| `plan006_progressive` | `plan043_slot_tokens_and_preferences_survive_undo_then_process_restart` | 新增 | 0.48968 |
| `plan006_progressive` | `v_flow_late` | 既有 | 0.34014 |
| `plan006_progressive` | `v_flow_mem` | 既有 | 0.36535 |
| `plan007_world3d` | `lighting_edit_only_authorizes_the_two_scene_model_fields` | 新增 | 0.24376 |
| `plan007_world3d` | `lighting_edit_rejects_invalid_bindings_before_provider_dispatch` | 新增 | 0.12593 |
| `plan007_world3d` | `v_world_fail` | 既有 | 0.28915 |
| `plan007_world3d` | `v_world_pick` | 既有 | 0.12809 |
| `plan008_live` | `v_live_app` | 既有 | 0.45175 |
| `plan008_live` | `v_live_fault` | 既有 | 3.60563 |
| `plan008_live` | `v_live_game` | 既有 | 0.39202 |
| `plan008_live` | `v_live_race` | 既有 | 0.00576 |
| `plan009_unified` | `v_unify_export` | 既有 | 0.63788 |
| `plan009_unified` | `v_unify_live` | 既有 | 0.54972 |
| `plan009_unified` | `v_unify_reset` | 既有 | 0.47089 |
| `plan009_unified` | `v_unify_world3d` | 既有 | 0.16546 |
| `plan010_studio` | `v_studio_edit_gpu` | 既有 | 1.49253 |
| `plan010_studio` | `v_studio_fail_close` | 既有 | 0.12697 |
| `plan010_studio` | `v_studio_modes` | 既有 | 0.99335 |
| `plan010_studio` | `v_studio_smoke` | 既有 | 0.87153 |
| `plan010_studio` | `v_studio_view3d_smoke` | 既有 | 1.24616 |
| `plan011_view3d_gpu` | `v_view3d_compile_render` | 既有 | 1.14371 |
| `plan011_view3d_gpu` | `v_view3d_edit_gpu_diff` | 既有 | 1.24456 |
| `plan011_view3d_gpu` | `v_view3d_fail_release` | 既有 | 1.57628 |
| `plan011_view3d_gpu` | `v_view3d_pick_sync` | 既有 | 1.10914 |
| `plan012_bundle` | `v_bundle_a2r_exe` | 既有 | 3.63418 |
| `plan012_bundle` | `v_bundle_ac_exe` | 既有 | 4.05087 |
| `plan012_bundle` | `v_bundle_cold_isolated` | 既有 | 2.74083 |
| `plan012_bundle` | `v_bundle_gate_fault` | 既有 | 1.80132 |
| `plan013_workbench` | `v_asset_workbench_import` | 既有 | 0.90254 |
| `plan013_workbench` | `v_multi_file_rename` | 既有 | 0.53115 |
| `plan013_workbench` | `v_scope_three_tiers` | 既有 | 0.17425 |
| `plan013_workbench` | `v_workbench_fault_undo` | 既有 | 1.06795 |
| `plan014_3d_outputs` | `v_out3d_a2r` | 既有 | 3.33494 |
| `plan014_3d_outputs` | `v_out3d_ac` | 既有 | 2.86786 |
| `plan014_3d_outputs` | `v_out3d_three_parity` | 既有 | 8.35290 |
| `plan014_3d_outputs` | `v_telemetry_report` | 既有 | 1.95051 |
| `plan015_launcher` | `v_launcher_create_app_2d_3d` | 既有 | 6.47185 |
| `plan015_launcher` | `v_launcher_no_project_smoke` | 既有 | 0.86698 |
| `plan015_launcher` | `v_launcher_recent_switch_release` | 既有 | 2.71264 |
| `plan015_launcher` | `v_launcher_settings_isolation` | 既有 | 1.76823 |
| `plan016_authoring_ui` | `v_ui_ai_bar_preview_accept` | 既有 | 1.24476 |
| `plan016_authoring_ui` | `v_ui_editable_inspector_undo` | 既有 | 1.06903 |
| `plan016_authoring_ui` | `v_ui_play_mode_keyboard_isolation` | 既有 | 0.81977 |
| `plan016_authoring_ui` | `v_ui_scope_confirm_modal` | 既有 | 1.15601 |
| `plan017_viewports` | `v_viewport_2d_canvas_pick_play` | 既有 | 1.94144 |
| `plan017_viewports` | `v_viewport_3d_highlight_edit` | 既有 | 1.30177 |
| `plan017_viewports` | `v_viewport_3d_orbit_zoom_pick` | 既有 | 1.28087 |
| `plan017_viewports` | `v_viewport_resize_parity` | 既有 | 2.01524 |
| `plan018_workbench_ui` | `v_ui_asset_import_swap_undo` | 既有 | 2.16987 |
| `plan018_workbench_ui` | `v_ui_multifile_tree_rename` | 既有 | 3.01444 |
| `plan018_workbench_ui` | `v_ui_workbench_error_surfaces` | 既有 | 1.61911 |
| `plan018_workbench_ui` | `v_ui_workbench_play_hides_drawer` | 既有 | 1.53350 |
| `plan019_export_ui` | `v_studio_one_click_bundle_ui` | 既有 | 3.86670 |
| `plan019_windowed_player` | `v_player_windowed_scene3d_smoke` | 既有 | 6.86555 |
| `plan019_windowed_player` | `v_player_windowed_topdown_smoke` | 既有 | 6.89148 |
| `plan019_windowed_player` | `v_player_windowed_widget_smoke` | 既有 | 3.05986 |
| `plan020_window_routing` | `v_window_create_mode_clicks_product_and_alt_picks` | 既有 | 0.91119 |
| `plan020_window_routing` | `v_window_edit_mode_picks_2d_and_3d` | 既有 | 3.00312 |
| `plan020_window_routing` | `v_window_export_buttons_open_modal_with_backend` | 既有 | 0.76822 |
| `plan020_window_routing` | `v_window_occluder_blocks_viewport_click` | 既有 | 1.92375 |
| `plan021_async_launcher` | `v_async_ai_progress_and_cancel` | 既有 | 0.51696 |
| `plan021_async_launcher` | `v_async_bundle_export_progress` | 既有 | 1.64510 |
| `plan021_async_launcher` | `v_launcher_open_arbitrary_project` | 既有 | 0.79816 |
| `plan021_async_launcher` | `v_launcher_trial_discard_and_accept` | 既有 | 3.66371 |
| `plan022_player_rich` | `v_player_scene3d_send_and_camera_diff` | 既有 | 7.08442 |
| `plan022_rich_rendering` | `v_audio_ogg_wav_load_and_playback` | 既有 | 1.04367 |
| `plan022_rich_rendering` | `v_rich_2d_sprite_and_generic_node_names` | 既有 | 4.44304 |
| `plan022_rich_rendering` | `v_rich_widget_multi_controls_and_inputs` | 既有 | 2.53031 |
| `plan023_creator_panels` | `hierarchy_tracks_exact_widget_keys_with_duplicate_labels` | 新增 | 0.31847 |
| `plan023_creator_panels` | `v_ai_scope_selector_and_memory_manager` | 既有 | 0.24701 |
| `plan023_creator_panels` | `v_hierarchy_selects_and_highlights_node` | 既有 | 1.52672 |
| `plan023_creator_panels` | `v_native_dialog_browse_fills_inputs` | 既有 | 0.78338 |
| `plan023_creator_panels` | `v_source_editor_save_diag_jump_and_undo` | 既有 | 0.32783 |
| `plan024_gizmos_and_editor` | `v_2d_gizmo_drag_updates_source_and_undo` | 既有 | 2.43578 |
| `plan024_gizmos_and_editor` | `v_3d_gizmo_axis_drag_updates_source_and_undo` | 既有 | 3.51449 |
| `plan024_gizmos_and_editor` | `v_diagnostics_one_click_ai_fix_repairs_broken_source` | 既有 | 0.32793 |
| `plan024_gizmos_and_editor` | `v_source_editor_syntax_highlight_and_line_gutter` | 既有 | 0.78123 |
| `plan025_gltf_3d_assets` | `v_gltf_import_validates_rejects_corrupt_and_hot_reloads` | 既有 | 1.37638 |
| `plan025_gltf_3d_assets` | `v_gltf_pbr_textured_render_pick_and_gizmo_edit` | 既有 | 1.27997 |
| `plan025_gltf_player` | `v_gltf_standalone_bundle_export_and_cold_player_render` | 既有 | 2.78125 |
| `plan026_real_e2e_polish` | `v_ai_provider_error_recovery_preserves_prompt_and_project` | 既有 | 0.45376 |
| `plan026_real_e2e_polish` | `v_real_cli_binaries_e2e_app_2d_3d_export_and_cold_run` | 既有长项 | 12.87538 |
| `plan026_real_e2e_polish` | `v_studio_shortcuts_ctrl_s_undo_and_layout_bounds_non_overlapping` | 既有 | 0.96822 |
| `plan027_autoui_theme` | `v_product_autoui_style_classes_preview_and_cold_player_parity` | 既有 | 2.62713 |
| `plan027_autoui_theme` | `v_real_multi_theme_screenshots_and_contrast` | 既有 | 4.30861 |
| `plan027_autoui_theme` | `v_studio_theme_tokens_switch_and_persist` | 既有 | 1.13003 |
| `plan028_minimal_ui` | `v_launcher_minimal_default_and_menu_modals` | 既有 | 1.71956 |
| `plan028_minimal_ui` | `v_real_minimal_ui_screenshots` | 既有 | 2.43810 |
| `plan028_minimal_ui` | `v_studio_minimal_default_and_menu_windows` | 既有 | 0.83245 |
| `plan029_tilemap_and_play_loop` | `v_2d_play_loop_60fps_physics_collision_and_cold_player` | 既有 | 6.45920 |
| `plan029_tilemap_and_play_loop` | `v_real_tilemap_studio_screenshots` | 既有 | 5.44558 |
| `plan029_tilemap_and_play_loop` | `v_tileset_and_autotile_paint_undo_persist` | 既有 | 1.87298 |
| `plan030_sprite_anim` | `v_ai_keyframe_gen_and_cold_player_anim_parity` | 既有 | 6.49510 |
| `plan030_sprite_anim` | `v_real_sprite_anim_screenshots` | 既有 | 6.13665 |
| `plan030_sprite_anim` | `v_sprite_anim_previewer_slice_speed_onion_and_persist` | 既有 | 1.75854 |
| `plan031_character_gear` | `v_character_foundry_deterministic_seed_and_batch_npcs` | 既有 | 2.69002 |
| `plan031_character_gear` | `v_real_character_and_wardrobe_screenshots` | 既有 | 7.61321 |
| `plan031_character_gear` | `v_wardrobe_gear_gen_tint_stats_and_cold_player_parity` | 既有 | 5.91348 |
| `plan032_skeleton_skinning` | `v_ik_solvers_keyframe_bake_and_cold_player_parity` | 既有 | 6.65399 |
| `plan032_skeleton_skinning` | `v_real_rig_skinning_and_ik_screenshots` | 既有 | 6.77093 |
| `plan032_skeleton_skinning` | `v_rig_hierarchy_bone_gizmo_and_weight_painting` | 既有 | 2.07057 |
| `plan033_fx_and_debug` | `v_fx_and_lighting_studio_edits_and_persists` | 既有 | 2.22409 |
| `plan033_fx_and_debug` | `v_inputmap_audio_rebind_and_play_sfx_with_debug_overlay` | 既有 | 2.40206 |
| `plan033_fx_and_debug` | `v_standalone_bundle_cold_player_fx_and_debug_parity` | 既有 | 6.45005 |
| `plan034_app_controls_persistence` | `v_cold_player_todo_app_crud_restart_persistence_and_screenshots` | 既有 | 5.11091 |
| `plan034_app_controls_persistence` | `v_studio_todo_list_tabs_controls_and_persistence` | 既有 | 1.28954 |
| `plan035_ai_pipeline` | `v_async_background_self_repair_recovers_first_attempt_compile_error` | 既有 | 2.26309 |
| `plan035_ai_pipeline` | `v_chinese_one_sentence_launcher_app_and_2d_generation` | 既有 | 4.85224 |
| `plan035_ai_pipeline` | `v_profile_aware_system_prompts_and_json_fences` | 既有 | 0.07416 |
| `plan036_torchkeep_2d_showcase` | `v_torchkeep_e2e_prompt_studio_export_and_cold_victory` | 既有长项 | 12.78883 |
| `plan036_torchkeep_2d_showcase` | `v_torchkeep_gameplay2d_rules_and_reset` | 既有 | 0.07072 |
| `plan037_focusflow_app_showcase` | `v_app_data_timers_search_and_tag_ergonomics` | 既有 | 0.09556 |
| `plan037_focusflow_app_showcase` | `v_focusflow_e2e_prompt_studio_export_and_restart_persistence` | 既有 | 6.55189 |
| `plan038_windows_acceptance` | `v_launcher_trial_clean_summary_and_offline_retry_guidance` | 既有 | 2.46480 |
| `plan038_windows_acceptance` | `v_windows_cjk_space_paths_shortcuts_multires_and_dual_showcase` | 既有长项 | 14.47934 |
| `plan039_3d_physics_and_camera` | `v_play3d_physics_ground_jump_wall_and_fall_respawn` | 既有 | 0.07786 |
| `plan039_3d_physics_and_camera` | `v_studio_3d_play_movement_camera_follow_and_edit_restore` | 既有 | 3.27407 |
| `plan040_3d_gameplay_and_studio` | `v_gameplay3d_rules_pickups_checkpoint_damage_victory_and_reset` | 既有 | 0.07794 |
| `plan040_3d_gameplay_and_studio` | `v_studio_3d_gameplay_modal_play_collect_victory_and_reset` | 既有 | 3.52459 |
| `plan041_3d_ai_pipeline` | `v_3d_system_prompt_and_template_registry_compat` | 既有 | 0.47354 |
| `plan041_3d_ai_pipeline` | `v_launcher_3d_chinese_prompt_repair_trial_and_ai_bar_hot_reload` | 既有 | 6.74860 |
| `plan042_skybeacon_3d_showcase` | `v_skybeacon_3d_e2e_launcher_studio_cjk_export_and_cold_victory` | 既有长项 | 12.81110 |
| `plan043_ai_scope` | `distinct_jobs_and_exact_clarification_targets` | 新增 | 0.05720 |
| `plan043_ai_scope` | `plan043_project_access_requires_a_real_empty_baseline_or_explicit_consent` | 新增 | 0.05548 |
| `plan043_ai_scope` | `plan043_runtime_replacements_must_load_and_cannot_inherit_an_unrelated_license` | 新增 | 0.03482 |
| `plan043_ai_scope` | `scoped_context_rejects_wrong_identity_unknown_targets_and_unrelated_edits` | 新增 | 0.06214 |
| `plan043_ai_ui` | `app_data_and_source_wait_for_reset_confirmation` | 新增 | 0.75457 |
| `plan043_ai_ui` | `app_data_preview_and_checkpoint_follow_direct_accept` | 新增 | 0.49997 |
| `plan043_ai_ui` | `late_launcher_cancel_does_not_clear_the_next_request` | 新增 | 0.11491 |
| `plan043_ai_ui` | `offline_and_scope_checks_precede_provider_dispatch` | 新增 | 0.15595 |
| `plan043_data` | `invalid_candidate_and_interrupted_metadata_commit_leave_prior_state_recoverable` | 新增 | 0.13456 |
| `plan043_data` | `legacy_manifest_and_unmanaged_files_are_not_assigned_licenses` | 新增 | 0.09392 |
| `plan043_data` | `provenance_survives_reopen_undo_redo_and_source_package_roundtrip` | 新增 | 0.15176 |
| `plan043_data` | `source_history_preserves_runtime_data_and_independent_design_saves` | 新增 | 0.11047 |
| `plan043_safe_edit` | `manual_save_preserves_draft_until_explicit_reset` | 新增 | 0.32509 |
| `plan044_component_pick` | `real_layout_distinguishes_duplicate_buttons_and_blank_space` | 新增 | 1.05947 |
| `plan044_source_keys` | `duplicated_buttons_and_direct_properties_rewrite_only_the_selected_span` | 新增 | 0.15543 |
| `plan044_source_keys` | `opposite_conditional_branches_with_the_same_label_have_different_keys` | 新增 | 0.06769 |
| `plan044_source_keys` | `plain_and_styled_text_use_av_leaf_indices_and_dynamic_text_is_read_only` | 新增 | 0.09742 |
| `plan045_product_only` | `app_toolkit_does_not_reflow_or_invoke_the_button` | 新增 | 1.56086 |
| `plan045_product_only` | `level_tools_are_contextual` | 新增 | 2.64301 |
| `plan045_product_only` | `plan047_idle_frames_and_input_drafts_do_not_refresh_the_whole_workspace` | 新增 | 0.95473 |
| `plan045_product_only` | `plan047_invalid_app_data_blocks_only_app_startup_and_preserves_the_file` | 新增 | 1.57870 |
| `plan045_product_only` | `sprite_tools_are_contextual` | 新增 | 2.04014 |
| `plan045_toolkit_scope` | `plan045_collection_preserves_the_unselected_middle_sibling` | 新增 | 0.11022 |
| `plan045_toolkit_scope` | `plan045_computed_text_is_readonly_and_model_edits_are_local` | 新增 | 0.07556 |
| `plan045_toolkit_scope` | `plan045_generated_json_has_no_invented_license` | 新增 | 0.05526 |
| `plan045_transform` | `level_transform_requires_three_numbers_and_keeps_strings_unquoted_in_the_inspector` | 新增 | 3.09023 |
| `plan045_transform` | `sprite_transform_preserves_invalid_draft_and_applies_only_the_selected_pair` | 新增 | 3.64538 |
