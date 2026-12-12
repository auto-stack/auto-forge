# AutoForge V2 · 实时编辑、状态保留与资源回退规范（`docs/specs/live-editing-and-state-preservation.md`）

> 2026-12-13 · 由 [PLAN-008](../plans/archive/008-live-editing-and-state-preservation.md) 交付，对应 `SD-LIVE-01`。当前已实证范围为 **Windows x86_64 ACE AV 会话与资产代次管理**；不承诺任意代码或任意 Schema 结构变更皆可热更新。

## 1. 兼容性分类与状态迁移白名单

`forge_runtime::live::classify_live_compatibility` 基于运行版与候选版 `ComponentEventSessionProgram::fields()`（字段名及类型拼写）和显式 `PreservationAllowlist` 判定更新类别：
1. **允许迁移字段 (`PreservationAllowlist`)**：显式允许 `input_text`、`player_x`、`player_y`、`quest_stage`、`quest_accepted`、`camera_angle`、`started` 等可序列化业务状态；**严禁**复制文件句柄、GPU 句柄、外部副作用计数器或执行栈。
2. **兼容更新 (`CompatibilityDecision::Compatible`)**：外观字面量（如颜色、文本、样式）修改、兼容纹理替换或保持状态字段名与类型不变的视图/逻辑调整。
3. **不兼容更新 (`CompatibilityDecision::Incompatible`)**：状态字段类型改变、被保留字段被移除/重命名或绑定断裂。拒绝静默切换，返回包含 `changed_fields`、`removed_fields` 与 `reset_scope` 的重置确认请求（`NeedsResetConfirmation`），由用户选择取消（继续运行旧会话）或显式 `Stop/Run`（`confirm_explicit_reset`）。

## 2. 隔离预览、帧边界提交与失败保持

- **隔离预览**：`begin_candidate_preview` 在独立编译与隔离 `PreviewSession` 中验证候选变更，不中断或修改运行中的 `LiveEditSession`；用户在预览期间追加的输入（如先输入“甲”，开启改色预览后追加“乙”）继续进入活会话。
- **帧边界提交与原生状态播种**：`accept_preview_at_frame_boundary` 在安全帧边界读取最新活状态（捕获完整“甲乙”或最新坐标/任务阶段/镜头角度），通过 `ComponentEventSessionProgram::open_session(&initials)` 原生状态播种构造新会话，**不重复派发 `Start` 也不重放历史输入/任务事件**。
- **故障原子性**：在候选准备失败或 `ForgeProject::apply_changeset` 写入失败（如 `PublishFault`）时，丢弃候选会话并保留原活会话继续响应输入；提交后经 `ForgeProject::open` / `recover` 恢复一致新版本。
- **源码撤销语义**：`undo_preserving_live_state` 回退源码修改（如撤销颜色变更），同时保留当前用户的实时输入（如“甲乙”），不回滚外部用户数据。

## 3. 后台资产代次竞态与最后引用释放

`forge_runtime::live::AssetGenerationManager` 按 `(project_id, object_key, generation)` 管理后台纹理/资源替换：
1. **最高有效代次优先**：仅当 `generation > current_gen` 且载荷校验有效（如合法 PNG 签名）时激活；先请求 A 后请求 B 且 B 先完成、A 迟到时，丢弃迟到 A（`DiscardedStale`）并保持 B。
2. **坏资产隔离**：校验失败返回 `RejectedCorruptKeepPrevious { zero_black_frame: true }`，保留上一有效资产，不产生黑帧。
3. **帧栅栏最后使用者释放**：被替换旧代次若仍持有 `AssetFramePin`，转入 `retired` 队列直到所有在途 CPU/GPU 帧引用释放完毕后才确定性释放。
4. **关闭回收**：`close()` 清理活动、退役及在途任务引用，关窗后迟到结果直接 `DiscardedClosed`，20 轮打开/切换/关闭循环验证零泄漏（`active_sessions == 0`, `active_staging_dirs == 0`, `total_runs == total_stops`）。
