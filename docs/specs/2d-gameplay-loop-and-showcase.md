# SD-GAME2D-01 · 2D 实时玩法状态机与 TorchKeep 实战规范

> `PLAN-036` 规范沉淀 · 2026-12-16 · 确立 `forge.gameplay2d.v1` 收集/巡逻/传送门状态机、Studio 试玩相机与冷启动 `torchkeep.exe` 同源契约。

## 1. 数据契约与状态机（`forge-runtime::gameplay2d`）

- 文档格式 `forge.gameplay2d.v1`（默认路径 `assets/gameplay/default.gameplay2d.json`），核心结构 `ForgeGameplay2dDoc` 包含：
  - `title`、`objective`、`max_hp`（默认 `3`）、`camera_follow`（默认 `true`）、`camera_smooth`（默认 `8.0`）。
  - `collectibles: Vec<CollectibleDef>`（支持 `coin` / `chest` / `key` / `potion`，含 `pos`、`radius`、`points`；拾取 `potion` 额外回复 `+1 HP` 至 `max_hp`）。
  - `hazards: Vec<HazardPatrolDef>`（沿 `start_pos <-> end_pos` 按 `speed` 往返巡逻，碰撞触发扣血与 `1.0s` 无敌保护窗口）。
  - `portal: GoalPortalDef`（支持 `requires_all_collectibles`；解锁后接触即达成 `Victory` 并奖励 `+500` 通关分；`HP <= 0` 触发 `GameOver`）。
- 运行时 `Gameplay2dRuntime::{from_doc, step, reset, portal_unlocked, hud_summary, draw_snapshot}` 驱动拾取、粒子爆发 `GameplayBurstDot`、伤害/无敌环、`Victory`/`GameOver` 状态冻结与一键重开（`reset()`）。
- 内置 `ForgeGameplay2dDoc::torchkeep_preset()` 对齐 `game-2d-adventure-mit`（32px 网格房间，`hero` 出生 `(64, 96)`，3 件初始遗物 + `Ember Slime` 巡逻怪 + `exit_portal (240, 160)`）；`SCENE2D_SYSTEM_PROMPT` 同步开放 `assets/gameplay/default.gameplay2d.json` AI 编辑说明。

## 2. Studio Play 集成与画布绘制（`forge-studio`）

- `StudioRuntime` 在进入 `InteractionMode::Play`（`Scene2D`）时加载 `Gameplay2dRuntime` 并保存 `pre_play_viewport`，退出 `Play` 时恢复。
- `step_play_frame` 驱动 `Play2dWorld` 与 `Gameplay2dRuntime` 协同步进：
  - 拾取触发 `"pickup"` SFX，受击触发 `"hit"` SFX，通关触发 `"victory"` SFX。
  - 开启 `camera_follow` 时按 `(camera_smooth * dt).clamp(0.05, 1.0)` 平滑跟随主角平滑平移视口。
  - `Victory`/`GameOver` 期间冻结物理移动，按 `R` 键调用 `gp.reset()` 与 `ensure_play_2d_world()` 完整重开。
- `Canvas2dProgram` 渲染传送门（`LOCKED`/`EXIT`）、金币/宝箱/钥匙/药水、巡逻敌人、爆发粒子与无敌闪烁光环；`VICTORY!` / `GAME OVER` 横幅固定于画布顶部居中（`y=54px`），不遮挡主角与传送门现场；`find_sprite_for_shape` 仅对主角实体回退 `atlas.png`，防止墙体与灯笼错误贴图拉伸。

## 3. 独立导出包与 `forge-player.exe` 冷启动同源（`forge-outputs` / `forge-player`）

- `forge-outputs::bundle` 新增 `BundleGameplay2d { gameplay_path }` 并于 `ProductShape::Topdown2d` 打包阶段复制 `assets/gameplay/*.json` 至 `bundle-manifest.json`。
- `forge-player` 本地镜像 `ColdGameplay2dRuntime`（零 `forge-*` / `ureq` / `auto-lang-cli` 依赖），提供完全一致的拾取、巡逻伤害、无敌帧、通关（`+500`）与 `R` 键重开、顶部平滑相机跟随、`VICTORY!/GAME OVER` 横幅及 `--input-script <start-end:key,...>` 离线实机通关回放能力，`PlayerSmokeReport` 输出 `gameplay_summary`。
- `forge-player::topdown_source_pairs` 与 `forge-outputs::ac::topdown_source_pairs` 统一使用 `Path::file_stem()` 解析模块名，彻底解决多目录 2D 工程（如 `src/front/app.at`）冷启动导出时报模块身份冲突的问题。
