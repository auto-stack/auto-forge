# SD-WINUX-01 · Windows 边界体验、中文路径加固与双成品综合验收规范

> `PLAN-038` 规范沉淀 · 2026-12-16 · 确立 Launcher Trial 可读摘要、离线/缺 Key 引导、含中文与空格的 Windows 路径编译打包闭环、全局快捷键（`F5`/`F3`/`Ctrl+S`/`Ctrl+Z`/`Ctrl+Y`/`Escape`）及多分辨率验收标准。

## 1. Launcher Trial 摘要与失败引导契约（`forge-studio::launcher` / `compositor`）

- **可读观察摘要（`summarize_observation`）**：禁止向 Launcher UI 暴露原始 `k=v`、`states={...}` 或 `entries=` 调试字符串；按原型域提取可读主题、UI 控件数或 2D/3D 场景元素与对象计数，格式如 `"Theme: <theme> · 2D Scene live (<n> shapes) (<m> live objects)"`。
- **Inline 失败引导（`format_launcher_error_guidance`）**：当模型生成超时、断网或 API Key 缺失（`401` / `unauthorized` / `timeout` / `network`）时，Launcher 保留用户当前 `prompt_draft`，并在卡片区域渲染 `launcher-error-guidance`（含可点击的一键 `"Retry"` `launcher-error-retry` 与 `"Open Settings"` `launcher-error-settings` 按钮），不再静默覆盖或丢弃提示词。

## 2. Windows 中文 CJK 字体与中文/空格路径全链路加固（`forge-outputs::bundle`）

- **ASCII 临时中转打包（`build_standalone_bundle`）**：当目标 `bundle_root` 路径包含非 ASCII 字符（如中文目录名）或空格时，先在全 ASCII 路径 `std::env::temp_dir().join("autoforge_bundle_stage_<seq>")` 下完成 AC/A2R 本机编译（规避底层 C/clang 工具链对非 ASCII 或含空格输出路径的兼容性问题），完成干净导出树校验后通过 `move_dir_replacing`（`fs::rename` 优先 + 跨盘 `copy_dir_recursive` 回退）原子放置至最终中文/空格目标目录。
- **双成品端到端实测验证**：从含中文与空格的工程目录（`"中文工程 空间/测试 工作区"`）打开并运行 FocusFlow 与 TorchKeep，导出至含中文与空格的产物目录（`"导出 成品/FocusFlow 番茄钟"`、`"导出 成品/TorchKeep 地牢"`），冷启动 `focusflow.exe` 与 `torchkeep.exe`（含 `--verify`、中文任务提交与全收集 `VICTORY` 通关）必须全链路通过且 CJK 字形无缺字/豆腐块。

## 3. Studio 全局快捷键、导出增强与多分辨率验收（`forge-studio`）

- **全局快捷键**：
  - `F5`：全局切换 `InteractionMode::Play` / `InteractionMode::Create`（返回 Create 时同步清理按键与拖拽状态）；
  - `F3`：切换 Play Debug 叠层；
  - `Ctrl+S` / `Ctrl+Z` / `Ctrl+Y`：触发源码保存、撤销与重做；
  - `Escape`：在 Play 模式下退回 `Create` 模式，非 Play 模式下关闭活动弹窗/菜单。
- **Export 弹窗增强**：构建成功后展示 `last_verify_status`（`"Self-check PASS: clean <AC|A2R> standalone bundle (0 leakage)"`）并提供 `"Open Output Folder"`（`export-open-dir-btn` -> `StudioOverlayMsg::OpenExportDir`，支持测试环境 `AUTOFORGE_NO_EXPLORER=1` 跳过外部 `explorer.exe` 进程拉起并记录 `last_opened_dir`）。
- **多分辨率与依赖边界**：在 `1024x700` 与 `1600x960` 分辨率下顶栏全部核心按钮均保持有效无右边缘裁切；`cargo tree -p forge-player --depth 1` 严禁引入任何 `forge-*`、`ureq` 或 `auto-lang-cli` 依赖。
