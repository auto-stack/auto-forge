# SD-GAME3D-01 · 3D 完整玩法循环、动态 VFX 与 3D 关卡工坊规范

> `PLAN-040` 规范沉淀 · 2026-12-17 · 建立与 2D `TorchKeep`（`SD-GAME2D-01`）对等的原生 `view-3d` 实时玩法状态机、动态 3D 粒子/光效合成、Play 高对比 HUD 与菜单驱动的「3D Gameplay & Atmosphere Studio」。

## 1. 3D 玩法文档契约与运行时状态机（`forge-runtime::gameplay3d`）

- **持久化契约**：`GAMEPLAY3D_SCHEMA = "forge.gameplay3d.v1"`，工程默认相对路径 `DEFAULT_GAMEPLAY3D_REL = "assets/gameplay/default.gameplay3d.json"`。
- **`ForgeGameplay3dDoc` 结构**：
  - `schema`、`title`、`atmosphere: Atmosphere3dPreset`（`Day` / `Dusk` / `Night`）、`spawn: [f32; 3]`、`max_hp: i32`、`unlock_required: usize`；
  - `collectibles: Vec<Collectible3dDef>`（`id`、`label`、`position`、`score`、`color`）；
  - `hazards: Vec<HazardPatrol3dDef>`（`id`、`label`、`waypoints`、`speed`、`radius`、`damage`）；
  - `checkpoints: Vec<Checkpoint3dDef>`（`id`、`position`、`radius`）；
  - `beacon: GoalBeacon3dDef`（`position`、`radius`、`victory_score`）。
- **`Gameplay3dRuntime`（`step(dt, player_pos, hazard_hit)`）**：
  - 每帧推进巡逻守卫往返插值、无敌闪烁计时器（`invuln_secs`）、粒子爆发物理模拟与旋转浮动相位；
  - 拾取水晶增加 `score` 与 `collected_ids` 并发出 `ParticleBurst3d`；触碰检查点刷新最近安全复活点；触碰巡逻守卫在非无敌状态下扣血并触发 `Hit` 事件与受击爆发粒子；
  - 集齐 `unlock_required` 颗水晶后解锁 `GoalBeacon`，主角走入灯塔范围即刻触发 `Gameplay3dOutcome::Victory` 与庆典 3D 粒子爆发；HP 归零触发 `Gameplay3dOutcome::GameOver`；
  - `reset()` 完整重置分数、HP、已拾取水晶、守卫相位与粒子列并保持开局配置一致；`dynamic_visuals()` 产出浮动旋转水晶、巡逻哨兵方块/胶囊、检查点光环、锁/解锁色灯塔光柱与粒子碎块；`dynamic_beacon_light()` 返回动态点光源脉动参数。

## 2. `View3dGpuSession` 氛围预设与动态点光源（`forge-runtime::view3d_gpu`）

- 在打开/重载 `View3dGpuSession` 时保存 `.at` 基础光照快照（`base_hemisphere`、`base_directionals`、`base_points`、`base_sky`、`base_fog`）。
- 通过 `set_atmosphere_override(Option<Atmosphere3dPreset>)` 实时切换晴空（`Day`）、黄昏（`Dusk`）与星夜（`Night`）天空颜色、雾效与方向/半球光色调，并与 `base_*` 干净叠加/还原。
- 通过 `set_dynamic_point_light(Option<([f32; 3], [f32; 3], f32)>)` 在每帧渲染中注入终点灯塔与爆发瞬间点光源脉冲。

## 3. Studio 3D Play HUD、音效联动与关卡工坊弹窗（`forge-studio`）

- **`gameplay3d_studio.rs`（「3D Gameplay & Atmosphere Studio」）**：
  - 收敛在顶部 `Studios` 菜单的 `"3D Gameplay & Sky"`（`open-gameplay3d-studio`），默认首屏保持零冗余控件（符合 `SD-MINUI-01`）；
  - 弹窗（`gameplay3d-studio-modal`）提供氛围光预设（`Day` / `Dusk` / `Night`）、水晶增减（`+ Crystal` / `- Crystal`）、`Cycle Max HP`、`Hazard +Speed` 与 `Save & Apply`（`gp3d-save`），持久化写回 `assets/gameplay/default.gameplay3d.json` 并同步到 `play_3d_atmosphere` 与 `play_gameplay_3d`。
- **`Play` 实时 HUD 与音效**：
  - 左上角高对比暗色半透明 `play-3d-hud` 实时显示关卡名、HP、已收集水晶进度（`Relics X/Y`）、得分（`Score`）与动态目标提示；
  - 拾取/受击/通关事件联动 `AudioEngine` 合成播放 `pickup`/`hit`/`victory` SFX，通关或失败时居中显示 `play-3d-banner` 并响应 `R` 键即时重置；
  - `compositor.rs::overlay_occluder_rects` 将 `gameplay3d-studio-modal` 纳入鼠标拾取遮挡保护，防止弹窗操作误触 3D Gizmo。
