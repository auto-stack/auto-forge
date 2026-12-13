# 多文件工程、三级作用域与资产工作台（SD-MULTI-01）

- **状态**：已实施并合入 `main`（`PLAN-013`，Windows `x86_64` 实证）
- **核心模块**：
  - `forge_project::refactor`（`MultiFileReference`, `CrossFileRenamePreview`, `build_multifile_reference_graph`, `plan_cross_file_rename`）
  - `forge_agent::{TargetScope::GeneratorRule, validate_proposal, AgentOrchestrator}`
  - `forge_app::scope`（`ScopeTier`, `ScopePreview`, `ScopeCoordinator`）
  - `forge_app::assets`（`AssetKind`, `AssetImportRequest`, `ImportedAssetReceipt`, `AssetWorkbench`）

## 1. 多文件引用图与原子跨文件重命名

1. 多模块 `.at` 工程通过 `SourceIndex::build` 复用 `ace_core::source::age_package::compile_age_package`（显式跳过 `pac.at`）完成整包绑定与编译检查。
2. `build_multifile_reference_graph(project, target_module, symbol_name)` 在注释与字符串掩码后精确提取四类引用：`Declaration`、`UseImport`（`use <mod>: <Sym>`）、`SceneInstanceType`（`<Sym> <inst> {`）及 `QualifiedUsage`（`<mod>.<Sym>` 或导入模块内标识符使用）。裸 `use <mod>` 不匹配无限定局部同名符号。
3. `plan_cross_file_rename` 校验新标识符合法性与模块内无命名冲突，按文件倒序生成原子字节替换，在产出 `Changeset` 前使用 `SourceIndex::build` 复验整包编译通过，并支持 `ForgeProject::apply_changeset`、`PublishFault` 故障恢复与 `ForgeProject::undo` 整组回滚。

## 2. 三级作用域确认体系

1. **`SingleInstance`**：无需额外弹窗确认；`validate_proposal` 严禁修改目标声明所在文件之外的任何 `.at` 文件。
2. **`ExplicitCollection`**：空集合直接拒绝并提示退回 `SingleInstance`；`confirmed == false` 时挂起 `JobState::NeedsClarification` 并拒绝提案；确认后仅允许修改清单成员所在文件。
3. **`GeneratorRule`**（`TargetScope::GeneratorRule { rule_key, affected_summary, confirmed }`）：目标 `rule_key` 缺失或声明为空时拒绝并提示退回 `SingleInstance`；`confirmed == false` 时经 `NeedsClarification` 收集确认，经 `answer_clarification` 恢复 `GeneratorRule { confirmed: true }` 继续规划与预览。

## 3. 安全资产工作台（`AssetWorkbench`）

1. 授权入口限定导入路径经 `check_path_within_root` 与 `normalize_rel_path` 校验且必须位于 `assets/` 下，拒绝 `..`、绝对路径、符号链接/Junction 与空 `license`。
2. `validate_asset_bytes` 在写盘前验证魔数与结构完整性：`Png`（`\x89PNG\r\n\x1a\n` header）、`MeshJson`（含 `vertices` 或 `meshes` 数组的合法 UTF-8 JSON）、`Ogg`（`OggS`）、`Wav`（`RIFF` + `WAVE`）。
3. 通过原子 `Changeset` 写入工程，并在挂接 `AssetGenerationManager` 时为 `Png` 自动执行 `request_replacement` → `complete_replacement` 代次热切换；`undo_last_asset` 同步回滚磁盘版本与运行时纹理代次。
