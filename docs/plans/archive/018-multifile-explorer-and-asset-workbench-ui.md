---
plan_id: PLAN-018
status: done
feature_name: AutoForge Workbench Drawers · 多文件目录重构与资产工作台 UI
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-016, auto-forge/PLAN-013]
supersedes_spec_components: []
new_spec_components: [docs/specs/desktop-workbench-drawers.md]
touched_goals: []
---

# PLAN-018 · Multi-File Explorer & Asset Workbench UI · 工程文件树与资产工作台

## 0. 变更摘要

2026-12-13 · Wave 3，r1。当前仅完成草案编制与静态复核，实施、构建与运行验收均未开始。

## 1. 目标

在 `auto-forge.exe` 左侧增加可折叠的 **Project Workbench 抽屉**，把 `PLAN-013` 已交付的多文件引用图、原子跨文件重命名与授权资产工作台（PNG / MeshJson / OGG / WAV）完整暴露给桌面创作者，实现所见即所得的多文件浏览、一键安全重命名与资产导入/撤销。

## 2. 架构方案

`StudioOverlayUi` 左侧可折叠抽屉（Tab：`Files` / `Assets`） ↔ `StudioRuntime` 持有 `AssetGenerationManager`、多文件选中状态、重命名预览状态与资产导入表单状态 → 直接调用 `forge_project::{build_multifile_reference_graph, plan_cross_file_rename}` 与 `forge_app::assets::AssetWorkbench`。

## 3. 技术栈

Windows `x86_64`、`forge-studio`、`forge-project::refactor`、`forge-app::assets`、`forge-runtime::live::AssetGenerationManager`、`iced` 0.14。

## 4. 需求分析与背景调查

依据 [多文件与资产规范](../specs/multifile-scope-and-assets.md) 与 [交互界面规范](../specs/desktop-interactive-authoring-ui.md)。`PLAN-013` 已打通多 `.at` 文件跨模块引用图与资产验证、热替换与事务恢复，但桌面端尚无法列出工程内的多文件列表、查看符号跨文件引用位置或从 UI 提交重命名与资产导入。

## 5. 详细设计

1. **左侧可折叠工作台抽屉（`crates/forge-studio/src/workbench.rs`、`studio_app.rs`）**：
   - 顶部工具栏增加 `Workbench` 折叠开关；仅在 `Create`/`Edit` 模式显示，`Play` 模式强制隐藏。
2. **`Files & Refactor` 标签页**：
   - 按字母序列出工程 `src/*.at` 与 `pac.at`（严格不暴露 `.forge/` 元数据）；点击文件切换当前源码只读/摘要预览，列出本模块符号。
   - 输入 `new_name` 并点击 `Preview Rename` → 调用 `plan_cross_file_rename` 展示受影响文件清单与引用条目数；点击 `Apply Rename` 执行 `Changeset` 提交并支持在右侧/顶部触发 `Undo` 整组回滚。
3. **`Assets` 标签页**：
   - 列出已受管 `assets/` 清单（路径、SHA-256 摘要、许可证）。
   - 提供导入表单（源文件路径 `source_path`、`AssetKind` 选择：PNG / MeshJson / OGG / WAV、目标 `rel_path`、`license` 文本输入）与 `Import Asset`、`Undo Last Asset` 按钮。
   - 内联展示 `AssetWorkbench::import_asset` 的校验失败消息（如魔数无效、空许可证、路径穿越 `..`），并保证失败不污染现有工程与实时纹理代次。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-WBDRAWER-01 | add | `docs/specs/desktop-workbench-drawers.md` | 当前 `refactor.rs` 与 `AssetWorkbench` 仅通过 API/测试调用 → 规定桌面左抽屉多文件浏览器、重命名预览框与资产导入热替换 UI 行为 | 完成创作者对多文件工程与媒体资源的日常桌面管理 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan018_workbench_ui.rs`，执行 `cargo test -p forge-studio --test plan018_workbench_ui -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-UI-MULTIFILE-TREE-RENAME` | 打开多文件 `topdown-2d` 工程，查看 `src/target.at`、`src/main.at`，预览并执行 `Lantern -> Beacon` 重命名后 `Undo` | UI 显示受影响文件为 `src/main.at` 与 `src/target.at`；Apply 后编译成功，Undo 整组恢复 `Lantern` |
| `V-UI-ASSET-IMPORT-SWAP-UNDO` | 通过 Assets 表单导入外部有效 PNG 与 MeshJson 至 `assets/...`，随后触发 `Undo Last Asset` | PNG 写入工程并同步触发 `AssetGenerationManager` 激活新代次；Undo 恢复磁盘与代次 |
| `V-UI-WORKBENCH-ERROR-SURFACES` | 提交损坏魔数 PNG、空 `license` 及 `../escape.png` 路径给 Workbench UI 表单 | 抽屉内联报错展示原因，工程未生成垃圾文件且原资产保持完好 |
| `V-UI-WORKBENCH-PLAY-HIDES-DRAWER` | 展开抽屉后从 `Edit` 切换至 `Play`，渲染帧并校验可见组件 | `Play` 模式下工作台抽屉隐藏，不占用视口也不截获产物鼠标事件 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `StudioOverlayUi` 左侧布局预算与 `AssetWorkbench` UI 状态字段，冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 实现 `workbench.rs` 左抽屉 UI（文件树/重命名预览/资产导入/内联报错）并通过 4 项 `V-UI-*` |
| AC-03 / work | T-05 复跑 `fmt --check`、`clippy --workspace --all-targets --no-deps -- -D warnings` 与全工作区回归 |
| AC-04 / review | T-06 独立复核 `.forge/` 不进入文件树及 `Play` 模式下左抽屉强制隐藏 |
| AC-05 / merge | T-07、T-08 沉淀 `desktop-workbench-drawers.md`、更新文档并归档合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核多文件树与 `AssetWorkbench` 状态接入 `StudioRuntime`，冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-studio/tests/plan018_workbench_ui.rs` 骨架。[AC-01]
- [x] T-03 / work（T-02）实现 `Files & Refactor` 多文件树与跨文件重命名预览 UI。[AC-02]
- [x] T-04 / work（T-03）实现 `Assets` 导入/热替换/报错 UI 并打通 `plan018_workbench_ui` 4 用例。[AC-02]
- [x] T-05 / work（T-04）复跑全工作区测试、`fmt --check` 与 `clippy` 零警告。[AC-03]
- [x] T-06 / review（T-05 停写）独立复审工程隔离（不展示 `.forge/`）与错误不落盘约束。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新计划索引与路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试、执行 `wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-018/auto-forge`，分支 `codex/plan-forge-018-dev`，记录目录 `D:/autostack/plan-artifacts/plan-018/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-018 r1 · outcome: pass（规划静态检查，未执行产品验证）。依赖 `PLAN-016`、`PLAN-013` 清晰。next: work，待 `PLAN-016` 合入后按 T-01 启动。
2026-12-13 · stage: closeout · PLAN-018 r1 · outcome: pass。完成 `workbench.rs` 左抽屉（Files/Assets、`.forge/` 排除、`plan_cross_file_rename` 预览/应用与 Undo、`AssetWorkbench` + `AssetGenerationManager` 热替换/撤销与错误内联拦截、`Play` 模式隐藏），修复 `preview.rs` `render_2d_framebuffer_hash` 负边界越界；`plan018_workbench_ui` 4/4、`forge-studio` 21/21、`fmt --check`、`clippy -D warnings` 全过，沉淀 `desktop-workbench-drawers.md` 并归档合入 `main`。

## 10. 待澄清事项

无阻断澄清项；导入 UI 表单先以输入框直接填入源文件路径实现确定性可脚本测试，不强制引入原生系统模态文件对话框阻塞无头测试。
