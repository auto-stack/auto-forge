# AutoForge V2 · Progressive Creation 与项目记忆（`docs/specs/progressive-creation.md`）

2026-12-13 · 由 [PLAN-006](../plans/archive/006-progressive-creation.md) 实证交付（AV 桌面范围，Windows `x86_64-pc-windows-msvc`）。

## 1. 创作槽位解析与单次在途引导（`forge-app/src/progressive.rs`）

- **`CreationSlot` 与源码真值**：`resolve_slot_binding` 严格从普通 `.at` 源码（`ForgeProject.source_files` + `SourceIndex`）判定入口是 `Unbound` 还是 `Bound`，禁止在 `.forge/` 侧车中保存或替代业务跳转逻辑。
- **触发门禁与防重入**：仅 `InteractionMode::Create` 下启用、无运行期错误且未绑定的入口触发引导；`Play` / `Edit`、禁用控件、普通报错与已绑定入口均直接走业务路径（`IgnoredBusinessRun`），零提问、零模型调用。同一入口连续重复触发复用唯一在途 `SlotQuestion` 或 `PreviewReady`。
- **提问、跳过、推迟与原子绑定**：游戏未绑定入口缺描述时固定提问 `"你希望的第一个场景是什么样的？"`，支持 `Describe`、`UseRecommendation`、`DeferLater` 与 `Cancel`；前置给定足够描述时直接进入隔离预览。`accept_slot_proposal` 在单一事务内原子提交入口绑定与目标实现；`undo()` 恢复 `Unbound` 时已确认记忆不会自动重新发布。

## 2. 按工程隔离的项目记忆（`ProjectMemoryStore` · `.forge/memory.json`）

- **结构化存储与脱敏**：仅保存经确认的偏好条目，锚定 `project_id`、修订号、`.at` 文件 SHA-256 摘要与 `SourceKey`，并通过 `SecretString` 脱敏工具过滤密钥。
- **跨工程隔离与失效清理**：`valid_preferences_for_context` 核验 `project_id`、目标 `SourceKey` 与所有锚定源码文件摘要；其他工程（如 B 工程）不可见 A 工程记录，被外部改动的源码或已删除条目不会进入模型上下文；更正/删除记忆不改动普通 `.at` 源码。

## 3. 晚回取消与故障恢复

- 工程关闭或取消后，`close_project` 立即关闭并回收该工程下的预览与任务状态，迟到模型回调与过期修订均被拒绝且零写入；绑定发布中遇到 `PublishFault` 时经 `ForgeProject::recover` 保证入口与目标原子共存或同步回退。
