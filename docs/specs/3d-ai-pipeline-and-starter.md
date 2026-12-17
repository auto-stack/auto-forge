# SD-AI3D-01 · 生产级 3D 起始模板与一句话 AI 3D 流水线规范

> `PLAN-041` 规范沉淀 · 2026-12-17 · 将 Launcher「3D Game」从文本占位页升级为开箱即玩的多平台 3D Sky Ruins 起始工程，打通中文一句话生成、`0..=2` 次诊断自修、离屏 3D Trial 试算与 Studio `AI Bar` 增量热重载闭环。

## 1. 生产级 3D 起始模板（`forge-app::prototype`）

- **`builtin_game_3d_adventure_template()`（`game-3d-adventure-mit`）**：
  - 入口源文件 `src/front/app.at`（与 `app-workbench-mit`、`game-2d-adventure-mit` 及 `LanguagePort::verify_view3d` 的 `"app"` 模块约定保持一致，零回退兼容 `plan015_launcher`）；
  - 预置 `SkyBeaconScene` `view-3d` 节点：透视相机 `cam`、半球光 `hemi`、主方向光 `sun`、神龛点光源 `shrine_glow`，以及 6 个可直接碰撞与跳跃攀爬的立体原语（宽大行走地面 `ground` `pickable: false`、跃层台面 `step_platform` / `upper_terrace`、西侧拱柱 `west_arch_pillar`、东侧哨塔 `east_watch_pillar` 与终点灯塔基座 `beacon_pedestal`）；
  - 配套初始关卡契约 `assets/gameplay/default.gameplay3d.json`（`ForgeGameplay3dDoc::skybeacon_preset()`）；
  - `TemplateRegistry::launcher_default_id_for(PrototypeKind::Game3D)` 返回 `"game-3d-adventure-mit"`，同时保留 `TemplateRegistry::default_id_for(PrototypeKind::Game3D) == "game-3d-home-mit"` 以兼容 `plan005`–`plan015`。
- **`primary_entry_rel_path(files)`**：统一解析 `"src/main.at"` 或 `"src/front/app.at"`，贯穿 `prepare_prototype_async`、`run_offthread_propose_with_repair` 与 `submit_prototype_inner`。

## 2. Profile 感知 3D 系统提示词与结构化自修（`forge-agent::provider`）

- **`VIEW3D_SYSTEM_PROMPT`**：完整约束 JSON-only 输出协议、`node <SceneName> { view-3d { ... } }` 各原语类型精确属性（`box`: `width`/`height`/`depth`、`cylinder`: `radius_top`/`radius_bottom`/`height`、`sphere`: `radius`）、可行走地面/台阶落差安全规则，以及 `assets/gameplay/default.gameplay3d.json`（`forge.gameplay3d.v1`）协同更新契约。
- **`build_prototype_model_prompt`**：针对 `game-3d-adventure-mit` 分支生成明确的 3D 场景与玩法联动指令，后台 `run_offthread_propose_with_repair` 对 `.at` 编译错误与策略错误自动注入 `SourceDiagnostic` 执行最多 `2` 轮自修。

## 3. 3D 离屏 Trial、中文一句话生成与 Studio `AI Bar` 热重载

- **`PreviewSession` `View3d` 观测扩展（`forge-runtime::preview`）**：提取 `primitives`、`lights`、`camera`、`collectibles`、`atmosphere` 与 `title` 至 `Observation.states`，支持 `PrototypeCoordinator::trigger_enter_game` 在点击「Try Interaction」时基于 `Gameplay3dRuntime` 真实推进一次 3D 玩法 Trial 步进。
- **Launcher 中文与离线回退（`forge-studio::launcher` / `compositor`）**：支持中文 Prompt 派生可读标题与 ASCII Slug，`StarterTemplateAgent` 根据日/夜/黄昏语义同步调整 `view-3d` 主光色调与 `default.gameplay3d.json` 氛围，`summarize_observation` 在 Trial 卡片展示可读 3D 统计摘要。
- **Studio `AI Bar` 增量热重载（`forge-studio::studio_app`）**：`accept_ai_proposal` 在变更涉及 `gameplay3d` 时同步重载 `gameplay3d_studio`、`play_3d_atmosphere` 与激活态 `play_gameplay_3d`，并随 `View3dGpuSession::reload_project_with_assets` 热更新至 3D 视口与 `Play` 玩法循环，无需重启工作室。
