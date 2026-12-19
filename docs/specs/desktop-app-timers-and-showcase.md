# SD-APPFLOW-01 · 实用桌面 App 计时器、交互手感与 FocusFlow 实战规范

> PLAN-047 更新。窗口重绘、工作台缓存、模块位置和计时持久化以[增量渲染与计时规范](incremental-render-and-modules.md)为准。

> `PLAN-037` 规范沉淀 · 2026-12-16 · 确立 `forge.app_data.v1` 倒计时/搜索/标签动作契约、独立窗口元数据继承与 `focusflow.exe` 跨重启持久化标准。

## 1. 实时计时器、搜索过滤与便捷动作契约（`forge-runtime::app_data` / `language`）

- **`AppTimerState` 与倒计时引擎**：`AppDataStore` 新增 `timers: BTreeMap<String, AppTimerState>`（默认包含 `pomodoro`: `1500.0s`），提供 `tick_timers(dt)`、`timer_mmss(id)` 与 `timer_ratio(id)`。计时归零时自动停止、重置剩余时间、递增 `completed_count += 1` 并将 `kv["sessions_done"]` 自增 `+1`。
- **新增声明式 `@...` 动作与 `on_submit` 解析**：
  - `@timer:start:<id>[:<secs>]` / `@timer:pause:<id>` / `@timer:reset:<id>[:<secs>]`
  - `@kv:inc:<key>:<delta>`
  - `@list:add:<list>:<input>[:<tag_kv>]`（支持附带当前所选标签入列）与 `@list:cycle_tag:<list>:<id>`（在 `["Focus", "Work", "Study", "Personal", "UI", "App"]` 间循环切换并即时持久化）
  - `language.rs` 扩展解析 `input` 节点上的 `on_submit:` / `onsubmit:` 属性至 `VerifiedWidgetElement.onclick_msg`。
- **多维实时过滤**：`filtered_list_items(list)` 依次按状态（`kv["filter"]`: `All|Active|Done`）、标签（`kv["tag_filter"]`）与关键词（`kv["search"]`，大小写不敏感匹配标题或标签）叠加过滤；`interpolate_template` 支持 `#{timer.<id>.mmss|state|completed|pct|ratio}` 与 `${timer.<id>.*}`。

## 2. Studio 交互联动与主题/模板基线（`forge-studio` / `forge-app` / `forge-agent`）

- `ProductSurfaceUi::render_widget_element` 支持 `text_input.on_submit` 回车直接添加任务、点击列表行 `[Tag]` 按钮触发 `@list:cycle_tag:...`、`@timer.<id>.ratio` 进度条绑定以及输入即搜（`InputChanged` 同步更新 `app_data.kv`）。
- `StudioRuntime::tick_app_timers(dt)` 与 `WindowedStudioApp` 在 `RedrawRequested` 期间自动推进运行中的计时器并持久化 `app_data.json`，倒计时结束触发 `"victory"` 音效；`StudioScriptAction::TickAppTimers { secs }` 支撑无头自动化验证。
- `builtin_app_workbench_template`（`app-workbench-mit`）默认内置 Focus Timer 卡片、任务标签筛选、关键词搜索与 `on_submit` 提交；`APP_SYSTEM_PROMPT` 同步开放全部新动作与计时器模板占位符。

## 3. 独立导出元数据继承与 `forge-player.exe` 冷启动闭环（`forge-outputs` / `forge-player`）

- `BundleUiPresentation` 新增 `window_title`（自源码 `var title` / `var window_title` 提取）与 `icon_path`（自动继承 `assets/logo.png`）；`WindowedPlayerApp` 使用继承标题设置桌面窗口标题。
- `forge-player` 本地镜像 `ColdAppTimerState`、全部 `@timer:*` / `@kv:inc` / `@list:cycle_tag` 动作与多维搜索过滤逻辑（严格保持零 `forge-*` / `ureq` / `auto-lang-cli` 依赖）。
- 由 `AppDataCheckpoint::load_for_app` 校验运行数据和种子文件。使用 `--data-file <path>` 首次冷启动时若目标尚不存在，校验成功后复制随包导出的种子 `app_data.json` 作为初始状态，后续变更持续写回该路径并在二次重启后完整保留任务、完成数与计时会话统计；CLI 新增 `--tick-secs <f32>` 与 `PlayerSmokeReport.app_summary`。
