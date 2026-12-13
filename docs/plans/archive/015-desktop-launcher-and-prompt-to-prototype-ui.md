---
plan_id: PLAN-015
status: completed
feature_name: AutoForge Desktop Launcher · 无参启动页、新建原型与本地模型设置
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-010, auto-forge/PLAN-011]
supersedes_spec_components: []
new_spec_components: [docs/specs/desktop-launcher-and-settings.md]
touched_goals: []
---

# PLAN-015 · Desktop Launcher & Prompt-to-Prototype UI · 无参启动页与本地设置

## 0. 变更摘要

2026-12-13 · Wave 3 首篇，r1。当前仅完成草案编制与静态复核，实施、构建与运行验收均未开始。

## 1. 目标

解除 `auto-forge.exe` 必须传 `--project <dir>` 才能启动的限制：在 Windows 桌面端提供双击即用的 **Launcher 启动页**（支持 App / 2D 游戏 / 3D 游戏 Prompt 一键创建、最近工程列表点击切换、以及严格隔离保存于用户数据目录的本地模型/API Key 设置面板），并打通 `winit` 键盘文字与修饰键事件到 `IcedSurface` 的真实输入路由。

## 2. 架构方案

`StudioCliArgs`（`project: Option<PathBuf>`, `home: Option<PathBuf>`） → `StudioShellState::{Launcher, Workspace}` → `LauncherSurfaceUi`（`PrototypeCoordinator` + `RecentProjectsStore` + `LauncherSettings`）↔ `StudioRuntime`（支持工程打开/关闭/跨类型切换与 GPU `View3dGpuSession` 释放）+ `winit::KeyboardInput` / `ModifiersChanged` → `iced_wgpu::core::keyboard::Event`。

## 3. 技术栈

Windows `x86_64`、`forge-studio`、`winit` 0.30、`iced` / `iced_wgpu` 0.14、`agp::host::iced_surface::IcedSurface`、`forge-app::{PrototypeCoordinator, RecentProjectsStore}`。

## 4. 需求分析与背景调查

依据 [路线图 Wave 3](../strategy/roadmap.md)、[桌面规范](../specs/desktop-studio-shell.md) 与 [原型引导规范](../specs/prompt-to-prototype.md)。目前 `PLAN-005` 已交付 `PrototypeCoordinator` 与 `RecentProjectsStore`，`PLAN-010` 已交付桌面 GPU 合成器，但 `auto-forge.exe` 在命令行缺失 `--project` 时直接报 `CliError::MissingProject` 退出，且 `window_event` 尚未将字符输入与修饰键路由至 `IcedSurface`。

## 5. 详细设计

1. **CLI 与隔离用户目录（`crates/forge-studio/src/cli.rs`、`settings.rs`）**：
   - 将 `StudioCliArgs::project` 改为 `Option<PathBuf>`，新增 `--home <dir>`（默认系统应用数据目录下 `AutoForge/`，测试可传入 `TempDir` 隔离）。
   - `LauncherSettings { base_url, model, api_key_env, default_output_root }` 持久化于 `<home>/settings.json`，`RecentProjectsStore` 持久化于 `<home>/recent-projects.json`，严格禁止写入任何工程根目录或 `.at` 源码。
2. **Launcher 与桌面状态机（`crates/forge-studio/src/launcher.rs`、`studio_app.rs`、`compositor.rs`）**：
   - `LauncherSurfaceUi` 实现 `SurfaceUi`：包含 `App` / `2D Game` / `3D Game` 类型按钮、目标工程路径/名称 `text_input`、创作 Prompt `text_input`、`Create Prototype` 按钮、`Recent Projects` 列表按钮，以及 `Settings` 折叠/保存区。
   - `StudioShell` 管理 `Launcher` ↔ `Workspace(Box<StudioRuntime>)` 转换：从 Launcher 创建或打开工程进入 `Workspace`；点击顶部栏 `Home` 返回 Launcher 或直接打开最近工程时，先显式关闭旧 `ForgeAppSession` 并销毁旧 `View3dGpuSession`，再切换新工程（支持 `WidgetApp` ↔ `View3d` 异构切换零残留）。
3. **真实键盘输入路由（`crates/forge-studio/src/compositor.rs`）**：
   - 追踪 `winit` `ModifiersState`，将 `WindowEvent::KeyboardInput` 转换为 `iced_wgpu::core::keyboard::Event::{KeyPressed, KeyReleased}` 并携带 `text` 与 `modifiers` 传入 `IcedSurface::frame`，使 `text_input` 真正支持键入与退格。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-LAUNCH-01 | add | `docs/specs/desktop-launcher-and-settings.md` | 当前无无参桌面启动与用户设置规范 → 规定 Launcher 新建/最近工程切换生命周期、键盘文本转发与设置/工程隔离边界 | 补齐双击桌面首屏入口并防止凭证污染工程 | AC-01..AC-05 |

## 6. 测试设计

新增 `crates/forge-studio/tests/plan015_launcher.rs`，执行 `cargo test -p forge-studio --test plan015_launcher -- --test-threads=1`：

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| `V-LAUNCHER-NO-PROJECT-SMOKE` | 不传 `--project`、仅传 `--home` 与 `--smoke-frames 2` 启动无头合成与脚本 | 进入 `LauncherSurfaceUi`，渲染输出非空白 PNG，无 `MissingProject` 错误 |
| `V-LAUNCHER-CREATE-APP-2D-3D` | 通过脚本依次在 Launcher 键入 Prompt 创建 `App`、`Game2D` 与 `Game3D` 工程 | 三类工程真实落盘并通过语言编译，工作区可正常渲染首帧并切换 Mode |
| `V-LAUNCHER-RECENT-SWITCH-RELEASE` | 从 `WidgetApp` 返回 Launcher 并点击最近 `View3d` 工程，再切换回 `WidgetApp` | 前一会话 `close` 释放且 `View3dGpuSession` 销毁，无残影或句柄泄漏，Recents 排序更新 |
| `V-LAUNCHER-SETTINGS-ISOLATION` | 保存 `base_url`/`model`/`api_key_env` 到 `<home>/settings.json` 并执行工程创建与源码检查 | 设置持久化于 `<home>`；新建工程目录、`.at` 源码与导出包均零凭证/设置泄漏 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核对 `iced 0.14` `text_input`/`keyboard::Event` 与 `PrototypeCoordinator`/`RecentProjectsStore` 接口并冻结至 `t01-freeze.md` |
| AC-02 / work | T-02..T-04 完成可选 `--project`、`settings.rs`、`launcher.rs`、`winit` 键盘转发与 4 项 `V-LAUNCHER-*` 全绿 |
| AC-03 / work | T-05 复跑 `fmt --check`、`clippy --workspace --all-targets --no-deps -- -D warnings` 与全工作区回归（保持 `plan010_studio` 全绿） |
| AC-04 / review | T-06 独立复核无参启动隔离、工程切换会话释放与零凭证泄漏 |
| AC-05 / merge | T-07、T-08 沉淀 `desktop-launcher-and-settings.md`、更新文档并归档合入 `main`，经 `wt-guard.ps1` 清树 |

## 8. 执行步骤

- [x] T-01 / work（前置）核 `iced` 0.14 键盘事件、`text_input` 与 `PrototypeCoordinator` / `RecentProjectsStore` 接口，冻结至 `t01-freeze.md`。[AC-01]
- [x] T-02 / work（T-01）新建 `crates/forge-studio/tests/plan015_launcher.rs` 骨架与脚手架。[AC-01]
- [x] T-03 / work（T-02）实现 `cli.rs` 可选 `--project`/`--home`、`settings.rs` 与 `winit` 键盘文本路由。[AC-02]
- [x] T-04 / work（T-03）实现 `launcher.rs`、`StudioShell` 切换逻辑并打通 `plan015_launcher` 4 用例。[AC-02]
- [x] T-05 / work（T-04）复跑全工作区测试、`fmt --check` 与 `clippy` 零警告。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查 Launcher 状态切换释放与设置/工程隔离边界。[AC-04]
- [x] T-07 / merge（T-06 通过）沉淀 Spec、更新计划索引与路线图并 `--no-ff` 合入 `main`。[AC-05]
- [x] T-08 / merge（T-07）在 `main` 复验全量测试、执行 `wt-guard.ps1` 清树并归档本计划。[AC-05]

拟用工作树 `D:/autostack/.wt/forge-015/auto-forge`，分支 `codex/plan-forge-015-dev`，记录目录 `D:/autostack/plan-artifacts/plan-015/auto-forge/`。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-015 r1 · outcome: pass（规划静态检查，未执行产品验证）。依赖 `PLAN-010`、`PLAN-011` 均已合入 `main`。next: work，按 T-01 启动。
2026-12-13 · stage: review/merge · PLAN-015 r1 · outcome: pass（`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与 `cargo test --workspace -- --test-threads=1` `78/78` 全绿，`docs/specs/desktop-launcher-and-settings.md` 已沉淀并归档合入 `main`）。

## 10. 待澄清事项

T-01 须确认 `iced_wgpu::core::keyboard::Event` 在 `iced 0.14.0` 与 `winit 0.30.13` 下的精确 keycode / `SmolStr` 文本映射字段。
