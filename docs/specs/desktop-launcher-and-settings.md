# AutoForge 桌面 Launcher 与本地设置规范（SD-LAUNCH-01）

- **状态**：已实施并合入 `main`（`PLAN-015`，Windows `x86_64` 实证）
- **核心模块**：
  - `forge_studio::cli`（`StudioCliArgs { project: Option<PathBuf>, home: Option<PathBuf>, ... }`）
  - `forge_studio::settings`（`LauncherSettings`, `resolve_studio_home`, `load_settings`, `save_settings`, `recent_store_path`）
  - `forge_studio::launcher`（`LauncherSurfaceUi`, `StarterTemplateAgent`, `create_prototype_from_launcher`）
  - `forge_studio::compositor`（`StudioShell`, `winit_key_to_iced`）

## 1. 无参桌面入口与状态切换

1. `auto-forge.exe` 允许省略 `--project` 启动并直接进入 `LauncherSurfaceUi`（不再返回 `MissingProject`）；传入 `--home <dir>` 可将用户设置与历史工程存储完全隔离。
2. `StudioShell` 在从 `Launcher` 打开工程、通过顶部栏 `Home` 返回 `Launcher`、或在 `Recent Projects` 列表切换工程（含 `UiWidget` ↔ `View3d` 异构切换）时，必须先关闭旧 `ForgeAppSession` 并清除 `StudioCompositor::view3d`，保证无句柄与 GPU 会话泄漏。

## 2. 三形态新建、真实键盘转发与设置隔离

1. `LauncherSurfaceUi` 支持选择 `App` / `2D Game` / `3D Game`、键入工程目录名与 Prompt 一键经 `PrototypeCoordinator::submit_prototype` → `accept_prototype` 创建可编译工程并刷新 `RecentProjectsStore`。配置真实 API Key 且勾选远程模式时使用 `RealHttpProvider`，离线模式使用确定性 `StarterTemplateAgent`。
2. `WindowedStudioApp` 将 `winit` `ModifiersChanged` 与 `KeyboardInput` 转换为 `iced_wgpu::core::keyboard::Event` 传入 `IcedSurface`，保障桌面 `text_input` 真实键入体验；`forge-studio/build.rs` 为 MSVC 链接 `/STACK:8388608` 栈空间。
3. `LauncherSettings` 仅保存至用户主目录 `<home>/settings.json`，绝不写入任何工程目录、`.at` 源码、`.forge/` 或打包产物目录。
