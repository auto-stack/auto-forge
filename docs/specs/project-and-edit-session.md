# AutoForge V2 · 工程模型与产品内编辑会话（`docs/specs/project-and-edit-session.md`）

2026-12-13 · 由 [PLAN-001](../plans/archive/001-age-project-and-visual-edit-session.md) 实证交付（AV 桌面范围，Windows `x86_64-pc-windows-msvc`）。

## 1. 权威普通源与项目模型（`forge-project`）

- **唯一业务真相**：用户工程内的普通 `.at` 源码与授权资产；`.forge/` 仅保存托管运行元数据（`manifest.json`、`journal.json`、`history.json`、`staging/`、`backup/`），不保存第二套业务状态。
- **修订与身份**：
  - `ProjectRevision { project_id, seq, files, assets, schema_id }` 使用 SHA-256 校验全部源码与资产。
  - `SourceKey { package, module, decl, instance_path, member_path }` 由 `ace-core`（`project_component_candidates` / `compile_age_package`）CST/AST span 派生，不依赖易失效的行号或内存地址。
  - 支持对已索引 `SourceKey` 的字面量/属性/实例改名（`EditIntent` → `Changeset`），修改仅替换目标 byte span，保留未修改文件与作者注释字节。
- **授权与事务持久化**：
  - `normalize_rel_path` 与 `check_path_within_root` 拒绝空路径、绝对路径、盘符、父目录穿越、`..`、`.forge/` 直写与 Windows reparse point / junction / symlink 逃逸。
  - `apply_changeset` 经 `.forge/staging/`、`backup/` 与 `journal.json` 执行；发生写故障后 `ForgeProject::open` 强制返回 `RecoveryRequired`，直到调用 `ForgeProject::recover` 恢复完整旧版或已提交新版。
  - `undo()` / `redo()` 经同一事务日志恢复源码快照并显式标记 `runtime_reset_required = true`（Stop/Run 重置）。

## 2. ACE/AGE 语言端口与隔离 AV 预览（`forge-runtime`）

- **`LanguagePort`**：直接消费 `ace-core`（`compile_component_event_program` / `compile_age_package`），诊断保留原文件相对路径与源码 span。
- **隔离 `PreviewSession`**：
  - 使用独立临时目录与 `PreviewGrants::default_minimal()`（`graphics=true, input=true, net=false, file_write=false`），显式拒绝越权 `net` 或 `file_write` grant。
  - 真实执行通过 `ace-av`（`ComponentEventSessionProgram` / `ComponentEventSession`）与 `age-ace-session`（`AgeSession`）。
  - `OwnerRegistry` 追踪会话与临时目录，`close()` 时释放全部句柄并满足 `total_runs == total_stops`、`active_sessions == 0`、`active_staging_dirs == 0`。
- **拾取与映射校验**：
  - `pick_at` 按 `Ui > SyntheticReadOnly > Scene2D` 与 `z_order` 命中可见实例并应用视口缩放/平移。
  - 无源码映射对象固定返回 `is_readonly = true` 与具体 `readonly_reason`，禁止猜测 `SourceKey`。
  - `validate_selection` 校验 `project_id`、`session_id`、`revision_seq`、`frame_seq` 与当前 `SourceIndex`，删除或过期目标拒绝写入。

## 3. 模式互斥与会话协调（`forge-app` + `apps/forge/src/front/app.at`）

- **`InteractionMode::{Create, Edit, Play}`**：
  - 弹窗与文本输入框优先消费点击，不向底层产品穿透。
  - `Create`（默认）执行已绑定产品动作或触发未绑定 `CreationSlot` 钩子；`Alt + Click` 或 `Pick` 工具仅执行选择。
  - `Edit` 仅执行选择并打开就近属性面板（业务增量为 0）。
  - `Play` 隐藏编辑器工具栏与属性面板，所有点击只交给产品，不触发创作引导。
  - 按下到释放由同一 `active_pointer_capture` 接收者消费；切换模式或失焦立即释放捕获。

## 4. 未交与后续范围（显式边界）

- 上下文 Agent 提案与真实模型调用：归 PLAN-002。
- 3D 视口拾取与实例编辑：归 PLAN-007。
- 兼容变更下保留业务运行状态：归 PLAN-008。
- AC 与 A2R 脱离编辑器独立输出：归 PLAN-004。
