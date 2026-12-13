---
plan_id: PLAN-023
status: done
feature_name: AutoForge Creator Power Panels · 源码编辑、诊断日志、层级大纲、AI作用域切换、项目记忆与原生文件框
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-018, auto-forge/PLAN-020, auto-forge/PLAN-021]
supersedes_spec_components: []
new_spec_components: [docs/specs/creator-power-panels.md]
touched_goals: []
---

# PLAN-023 · Creator Power Panels (Source Editor, Diagnostics, Hierarchy, Scope Picker, Memory & File Dialog)

## 0. 变更摘要

2026-12-13 · Wave 3.5 收官计划，r1。补齐全套桌面高阶创作面板与工作流：完整 `.at` 源码编辑器、结构化编译诊断/控制台面板、2D/3D 场景层级大纲树、AI 栏显式作用域切换器、`.forge/memory.json` 可视化管理与 Windows 原生文件/目录选择框接入。

## 1. 目标

补足目前只能在“简单改数值”和“外部手改文件/路径字符串”之间切换的断层：让桌面创作者可以在 Studio 内部直接编辑保存源码并查看带文件行号的编译诊断、在层级大纲里选中任意节点（即使被遮挡）、显式以“单个 / 集合 / 生成规则”范围驱动 AI、可视化管理项目记忆，并通过系统原生文件/目录框选择工程、资产与导出目录。

## 2. 架构方案

1. `crates/forge-studio/src/file_dialog.rs`：定义轻量原生 Windows Win32 (`GetOpenFileNameW` / `SHBrowseForFolderW` 或标准 COM/dialog 封装，仅用已锁定 `windows-sys` 或无冲突零重型新依赖，并支持测试注入桩 `DialogOverride`)；
2. 扩展 `WorkbenchUiState` 增加四个实用标签与子面板：`Files`（升级为完整多行可编辑 `.at` 源码编辑区 + `Save Source` / `Revert` 提交至 `ForgeAppSession` 支持 Undo 与状态保留）、`Hierarchy`（树形节点列表联动 `Selection` 与 2D/3D 高亮）、`Diagnostics`（列出 `SourceDiagnostic` 与运行日志，点击定位选中文件/行）、`Memory`（基于 `ProjectMemoryStore` 查看/修改/删除用户偏好，严禁出包）；
3. 底部 `studio-ai-bar` 增加作用域切换按钮 `Single` / `Collection` / `Rule`，切换 `Collection`/`Rule` 发送请求直达 `ScopeCoordinator` 与确认弹窗。

## 3. 技术栈

Windows `x86_64`、`forge-studio`、`forge-project`、`forge-runtime`、`forge-app`、`iced` 0.14（`text_editor` 控件或行缓冲区输入 + `scrollable`）。

## 4. 需求分析与背景调查

依据 [交互模型](../design/interaction-model.md#L29-L36)、[架构 §6](../design/architecture.md#L50-L52) 与 [工作台抽屉规范](../specs/desktop-workbench-drawers.md)。此前左抽屉 `Files` 只有 8 行只读摘要；`ProjectMemoryStore` 尚无界面；3D 被遮挡节点无大纲入口；`scope_modal` 在桌面端缺少显式选择器触发；所有路径输入都无浏览按钮。

## 5. 详细设计

1. **多行源码编辑器与诊断面板（`crates/forge-studio/src/workbench.rs`, `studio_app.rs`）**：
   - 选中 `.at` 文件加载完整内容至源码编辑缓冲区；点击 `Save Source` 经 `ForgeAppSession::apply_file_edit_live`（或兼容热更新前门）编译提交；失败时自动保留编辑并把精确 `SourceDiagnostic`（`rel_path`, `line`, `message`）渲染至 `Diagnostics` 面板，支持一键点击诊断跳转到对应文件；合法保存可 `Ctrl+Z` / `Undo` 整组回滚。
2. **场景层级大纲（`workbench-tab-hierarchy`）**：
   - 从 `VerifiedKind::{UiWidget, Scene2D, View3d}` / `source_index` 提取结构化节点与实例列表；在面板点击节点即更新 `session.selection`、`inspector` 与 2D/3D 视口高亮。
3. **AI 作用域显式选择器与项目记忆管理器**：
   - AI 对话栏增加 `ai-scope-single`、`ai-scope-collection`、`ai-scope-rule` 三个切换开关；选中 `Collection` 或 `Rule` 并提问时直接激活 `studio-scope-modal`（同源复用已有 `ask_ai_from_scope` 链路）。
   - `workbench-tab-memory` 读取与写入 `.forge/memory.json` 偏好条目的查看、更正文本与删除条目按钮，并校验不会混入 `export_source_package` 或独立导出包。
4. **Windows 原生文件/目录选择封装（`crates/forge-studio/src/file_dialog.rs`）**：
   - 为 Launcher（`Open Browse...`）、Assets（`Browse File...`）与 Export Modal（`Browse Folder...`）接入可测试注入的非阻塞文件框调用器。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-POWERPANELS-01 | add | `docs/specs/creator-power-panels.md` | 当前缺完整源码编辑、诊断列表、层级大纲、AI作用域UI、记忆面板与文件选择框 → 规定完整创作者高阶工作台面板、诊断定位与系统文件选择契约 | 让创作者无需离开桌面即可完成深度开发与调试 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan023_creator_panels.rs`，执行 `cargo test -p forge-studio --test plan023_creator_panels -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `v_source_editor_save_diag_jump_and_undo` | 在源码编辑区写入语法错误点击保存 → 跳转诊断面板定位并修正保存 → `Undo` | 错源被前门拒绝并在 `Diagnostics` 列出文件行号；修后热更新生效；`Undo` 恢复原源码 |
| `v_hierarchy_selects_and_highlights_node` | 在 `Hierarchy` 面板点击 `beacon_south` / `Lantern` 等场景节点 | 同步更新 `session.selection`、右侧 `Inspector` 与 2D/3D 视口高亮 |
| `v_ai_scope_selector_and_memory_manager` | 切换 `ai-scope-rule` 发请求确认，随后在 `Memory` 标签增删偏好并检查导出的源码包 | `ai-scope-rule` 弹窗走通确认；记忆编辑持久化至 `.forge/memory.json` 且出包零泄漏 |
| `v_native_dialog_browse_fills_inputs` | 注入 `FileDialogOverride` 分别触发 Launcher / Asset / Export 的 `Browse...` | 精确填充对应输入框状态并正常完成打开/导入/导出，不阻塞无头测试 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `iced` `text_editor` 可用性与 `ForgeProject`/`ProjectMemoryStore` API，冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 交付源码编辑器、诊断、层级树、作用域切换、记忆管理、原生选择框与 4 项验证 |
| AC-03 / work | T-05 复跑 `fmt --check`、`clippy -D warnings` 与全工作区回归 |
| AC-04 / review | T-06 独立复核错误源码不落盘及 `.forge/memory.json` 与产品零泄漏 |
| AC-05 / merge | T-07、T-08 沉淀 `creator-power-panels.md`、更新台账/路线图并 `--no-ff` 合入 `main` |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `iced` 编辑控件与 `ProjectMemoryStore` / `FileDialog` 封装边界，冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-studio/src/file_dialog.rs` 与 `plan023_creator_panels.rs` 测试骨架。[AC-01]
- [x] T-03 / work（T-02）实现源码编辑/诊断跳转/层级大纲与高亮联动。[AC-02]
- [x] T-04 / work（T-03）实现 AI 作用域切换与 `.forge/memory.json` 管理面板并打通全部 4 项测试。[AC-02]
- [x] T-05 / work（T-04）复跑 `fmt --check`、`clippy -D warnings` 与全 `forge-studio` 回归。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查错源不落盘/保留旧运行态与 `.forge/memory.json` 出包零泄漏。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新计划索引/路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）复验 `main`、`wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-023/auto-forge`，分支 `codex/plan-forge-023-dev`，记录目录 `D:/autostack/plan-artifacts/plan-023/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-023 r1 · outcome: pass（规划静态检查）。
2026-12-13 · stage: review+merge · PLAN-023 r1 · outcome: pass（`fmt --check`、`clippy -D warnings`、`cargo tree -p forge-player` 零禁用依赖、`plan023_creator_panels` `4/4`、`forge-studio` `37/37` 全绿，已归档并合入 `main`）。

## 10. 待澄清事项

无阻断澄清项；文件对话框默认使用 Windows 原生 Win32 API（无需在离线环境中下载额外第三方 crate），并通过 trait 桩保证测试确定性。
