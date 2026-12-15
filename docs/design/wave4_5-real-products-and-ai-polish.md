# AutoForge V2 · Wave 4.5 真实成品实战与 AI 生成 Windows 体验收官设计

> 2026-12-16 · 在 Wave 4（`PLAN-029`–`PLAN-034`）补齐 2D 物理/TileMap、精灵动画、捏脸换装、骨骼 IK、FX 光影、音效输入以及实用 App 控件与持久化底座之后，Wave 4.5（`PLAN-035`–`PLAN-038`）聚焦打通 **“一句话 Prompt → 生成完整工程 → 在 Studio 迭代微调 → 导出独立 `.exe`”** 端到端链路中的模型提示词、异步自修复、玩法/效率最后一公里与 Windows 边界手感，并通过两个真实成品完成全链路实机收官验证。

## 1. 代码现状核查发现的 5 类核心断点

通过对 `forge-agent`、`forge-app`、`forge-studio`、`forge-runtime`、`forge-outputs`、`forge-player` 现网代码的逐文件核查，当前链路存在以下 5 类明确断点：

1. **Launcher 默认离线且未统一接通 `~/.arkcli`**：
   - `crates/forge-studio/src/settings.rs` 中 `prefer_remote_provider` 默认为 `false`，且 `LauncherSurfaceUi` 设置弹窗缺少开启开关；
   - `crates/forge-studio/src/launcher.rs`（`prepare_launcher_prototype`）仅读取 `settings.api_key_env`，未复用 `RealHttpProvider::from_env_or_arkcli()`；
   - 中文 Prompt 在 `sanitized_project_slug` 中被完全剥离 ASCII 非法字符，导致默认工程目录名与标题退化为 `app_starter` / `game2d_starter`。
2. **内置起始模板与模型 Prompt 停留在 PLAN-002/005**：
   - `crates/forge-app/src/prototype.rs` 的 `builtin_game_2d_template()` 仍是纯文字占位 `widget App`（`"Awaiting first scene (006)"`），`build_prototype_model_prompt` 仍明文禁止模型生成 2D 实体；
   - `builtin_app_template()` 仅包含静态 3 按钮笔记页，未启用 `PLAN-034` 的多页导航、动态滚动列表、`app_data.json` 持久化与 AutoUI 主题样式。
3. **LLM System Prompt 缺少 Wave 4 完整 DSL 契约**：
   - `crates/forge-agent/src/provider.rs::build_system_prompt` 仅覆盖基础 `col`/`row`/`text`/`button` 示范，未覆盖 `PLAN-034` 控件与 `@page:`/`@list:`/`@kv:`/`#{...}` 插值协议，也未覆盖 `Scene2D` 节点及 Wave 4 `assets/*.json` 配置契约；
   - `RealHttpProvider` 尚未将流式 `reasoning_content` 映射为 `ContentBlockDelta::ThinkingDelta`，且请求超时仅 `60s`–`90s`。
4. **异步链路缺少后台自动修错循环（Async Self-Repair）**：
   - Studio 异步 AI 提案链路（`crates/forge-studio/src/jobs.rs` + `studio_app.rs::stage_provider_reply`）在首轮 `ace-core` 编译校验报错时即直接返回 `CompileFailed`，未像同步循环那样把诊断回喂模型做 `0..=2` 次后台自修；
   - Launcher 试玩创建也需在后台工作线程内完成多轮编译验证与自修，避免阻塞主窗口线程。
5. **真实成品闭环的最后一公里缺口**：
   - **2D 小游戏缺完整玩法与镜头手感**：缺少可收集物品（金币/宝箱/钥匙）、巡逻/伤害敌人与无敌帧、终点传送门通关判定、胜负重开（`R`）、Play 平滑相机跟随及游戏内 HUD；
   - **实用桌面 App 缺实时节奏与检索手感**：缺少倒计时/番茄钟 Ticker（`@timer:*` + `#{timer.*.mmss}`）、输入框回车提交（`on_submit`）、关键词搜索筛选、标签循环选择与独立包继承应用标题/图标/种子数据；
   - **Windows 边界体验缺最后打磨**：Launcher Trial 卡片暴露原始 `states={...}` 调试字符串；模型断网/缺 Key 提示不够直观；中文 CJK 字体渲染与中文路径导出、快捷键统一及多分辨率窗口布局需全量实机压测核验。

## 2. Wave 4.5 架构与验证原则

1. **严格只读兄弟仓**：`D:\autostack\auto-lang` 与 `D:\autostack\auto-ui` 保持零修改；`forge-player` 保持零禁用依赖（零 `forge-*`、`ureq`、`auto-lang-cli`）。
2. **模板向后兼容与渐进升级**：保留旧模板 ID（`app-notes-mit` / `game-2d-home-mit` / `game-3d-home-mit`）确保 `plan005`–`plan034` 既有测试零回退；新增生产级默认模板 `app-workbench-mit` 与 `game-2d-adventure-mit` 供极简首屏默认生成使用。
3. **恪守 `SD-MINUI-01` 极简原则**：保持默认首屏“三选一 + Prompt 输入框”与 Studio 极简视图，所有新增配置项（如 `Prefer Remote AI`、导出自检入口）收敛在既有菜单弹窗内。
4. **双真实成品全链路实战收官**：
   - **2D 小游戏成品「TorchKeep（地牢寻宝冒险）」**：一句话 Prompt 生成 → Studio 使用 TileMap/AutoTile、角色换装、火把光影/粒子与 AI Bar 微调 → 导出独立 `torchkeep.exe` → 冷启动实机收集通关并人工逐张核验截图；
   - **实用桌面 App 成品「FocusFlow（番茄钟 + 待办工作台）」**：一句话 Prompt 生成 → Studio 切换 AutoUI 主题并用 AI Bar 增量迭代专注统计与标签筛选 → 导出独立 `focusflow.exe` → 冷启动实机运行倒计时、增删搜改任务并跨重启持久化核验。

## 3. Wave 4.5 计划分解（`PLAN-035`–`PLAN-038`）

执行顺序：`035 → 036 → 037 → 038`。

| 计划 | 聚焦能力 | 核心交付 | 规范 ID |
|---|---|---|---|
| **PLAN-035** | 一句话 AI 生成链路、Wave 4 DSL 提示词与后台自动修错 | 按画像注入完整 `.at` + Wave 4 DSL System Prompt、打通 `~/.arkcli` 与中文标题/Slug、生产级默认模板 `app-workbench-mit` / `game-2d-adventure-mit`、后台 `0..=2` 次异步编译诊断自动修错 | `SD-AIPIPE-01` |
| **PLAN-036** | 2D 完整玩法闭环与「TorchKeep」小游戏实战 | `Gameplay2dState`（收集/巡逻敌人/掉血无敌帧/通关传送门/重开）、Play 平滑相机跟随与 HUD、冷包 `BundleGameplay2d` 同源运行、端到端打造 `torchkeep.exe` 并通关截图 | `SD-GAME2D-01` |
| **PLAN-037** | 实用桌面 App 计时器/检索手感与「FocusFlow」实战 | `app_data` 实时倒计时（`@timer:*` + `#{timer.*.mmss}`）、`on_submit` 回车提交、搜索过滤/标签循环、冷包标题主题与种子数据继承、端到端打造 `focusflow.exe` 并跨重启截图 | `SD-APPFLOW-01` |
| **PLAN-038** | Windows 边界体验收官、中文加固与综合验收 | 清除 Launcher 调试串优化 Trial 摘要、断网/缺 Key 引导重试、中文 CJK 渲染与含中文/空格路径导出加固、快捷键与多分辨率响应走查、双成品综合视觉验收 | `SD-WINUX-01` |
