# AutoForge V2 · Wave 5 3D 真实游戏闭环与「SkyBeacon」实战成品设计

> 2026-12-17 · 在 Wave 4 / Wave 4.5 已交付完整实用桌面 App（FocusFlow）与 2D 实时地牢游戏（TorchKeep）之后，Wave 5（`PLAN-039`–`PLAN-042`）聚焦补齐 **App / 2D / 3D 三大创作形态的最后一块实战拼图**，打通 **“一句话 Prompt → 真实可玩 3D 场景生成 → Studio 3D 编辑/关卡与光影微调 → 一键导出独立 3D `.exe` 并通关验证”** 全链路。

## 1. 现网 3D 代码基线核查与 4 类核心断点

通过对 `forge-app`、`forge-agent`、`forge-runtime`、`forge-studio`、`forge-outputs`、`forge-player` 现网 3D 相关代码的核查，当前距离“真正可游玩、可由 AI 创造并可独立交付的 3D 成品”存在以下 **4 类明确断点**：

1. **Launcher 默认 3D 模板与 AI 提示词停留在占位页阶段**：
   - `crates/forge-app/src/prototype.rs` 中 `TemplateRegistry::launcher_default_id_for(PrototypeKind::Game3D)` 仍指向旧版 `game-3d-home-mit`（`builtin_game_3d_template()`），生成的是纯文本占位 `widget App`（`"Awaiting first 3D scene (006/007)"`），而非可直接在 GPU 渲染的原生 `view-3d` 工程；
   - `crates/forge-agent/src/provider.rs` 的 `VIEW3D_SYSTEM_PROMPT` 仅描述基础静态 `view-3d` 原语，缺少 3D 玩法配置（`assets/gameplay/default.gameplay3d.json`）与 GLB 资产挂载契约。
2. **`View3dGpuSession` 仅有静态展示与 Edit Gizmo，缺少 Play 实时角色控制与物理碰撞**：
   - `crates/forge-runtime/src/view3d_gpu.rs` 已具备 `ObservedLightingEnvScene` 解析、GLB 替换、轨道/平移/缩放相机、`raycast` 拾取与 Edit 轴向 Gizmo；
   - 但缺乏 `Play` 模式下的第三人称/肩后跟随相机、带重力和跳跃（`WASD` + `Space` + 地面吸附）的 3D 角色控制器、3D AABB 平台/墙体滑动碰撞解析，以及每帧动态注入主角/收集物/敌人/粒子实例到 GPU 绘制批次的统一通道。
3. **缺少 3D 完整玩法循环、动态特效与菜单驱动的 3D 工坊弹窗**：
   - 相比 2D 已有 `Gameplay2dRuntime`（`PLAN-036`）与 FX/光影工坊（`PLAN-033`），3D 尚无对等的 `ForgeGameplay3dDoc`（`forge.gameplay3d.v1`：晶体/钥匙收集、3D 巡逻守卫与无敌帧扣血、坠落重生点、集齐解锁灯塔传送门、Victory/GameOver 与 `R` 键重开）、拾取/受击/通关 3D 粒子爆发与 SFX 联动、Play 游戏内 HUD，以及不破坏 `SD-MINUI-01` 极简默认界面的「3D Gameplay & Atmosphere Studio」菜单弹窗。
4. **独立产物包与 `forge-player.exe` 缺少 3D 可游玩闭环**：
   - `crates/forge-outputs/src/bundle.rs` 尚未封装 3D 玩法文档（`BundleGameplay3d`）及动态材质/重生点参数；
   - `crates/forge-player/src/main.rs` 的 `Scene3dBackend` 当前仅能加载静态 `LightingEnvSession` 并用鼠标轨道旋转浏览，无法冷启动运行主角移动跳跃、3D 碰撞、收集通关 HUD、`--input-script`（`w`/`a`/`s`/`d`/`space`/`r`）、`--smoke-frames` 与 `--report` 玩法摘要验证。

## 2. Wave 5 架构与约束原则

1. **严格只读兄弟仓**：`D:\autostack\auto-lang` 与 `D:\autostack\auto-ui` 保持零修改；所有 3D 物理、玩法状态机、动态批次叠层与独立玩家能力均在 `auto-forge` 内闭环完成。
2. **`forge-player` 零禁用依赖红线**：严格通过 `cargo tree -p forge-player --depth 1` 审计，`forge-player` 严禁依赖任何 `forge-*`、`ureq` 或 `auto-lang-cli` crate。
3. **向后兼容旧测试并恪守 `SD-MINUI-01` 极简规范**：
   - 保留 `game-3d-home-mit` ID 不变，确保 `plan005`–`plan015` 既有回归零回退；新增生产级 `game-3d-adventure-mit` 作为 `launcher_default_id_for(PrototypeKind::Game3D)`；
   - Studio 默认视图保持极简，新增「3D Gameplay & Atmosphere Studio」统一从顶部 `Studios` 菜单进入，不增加常驻侧边栏；
   - 全部自动化测试严格遵守 Windows 路径/中文加固（`SD-WINUX-01`）与多帧视觉 PNG 人工审片门槛。
4. **Wave 5 实战标杆成品「SkyBeacon（浮空灯塔遗迹 3D 探险）」**：
   - 一句话中文 Prompt 生成 → Launcher 生成实时可试玩 `view-3d` 原型 → 在 Studio 通过 3D Gizmo、GLB 导入、`3D Gameplay & Atmosphere Studio` 及 AI Bar 调整平台/水晶/巡卫/日落光影 → 导出至含中文与空格路径的独立 `skybeacon.exe` → 冷启动实机奔跑跳跃集齐 3 枚能量水晶并点亮浮空灯塔达成 `VICTORY!`，全程人工检视多张渲染截图。

## 3. Wave 5 计划分解（`PLAN-039`–`PLAN-042`）

执行顺序：`039 → 040 → 041 → 042`。

| 计划 | 聚焦能力 | 核心交付 | 规范 ID |
|---|---|---|---|
| **PLAN-039** | 3D 角色控制器、AABB 物理碰撞与跟随相机 | `Play3dWorld`（`WASD`/视角相对移动、重力/跳跃/地面着陆与坡台台阶、3D AABB 滑动碰撞、坠落复位）、`View3dGpuSession` 每帧动态角色与阴影批次注入、Play 平滑跟随相机与 Studio Play 键盘联动 | `SD-PHYS3D-01` |
| **PLAN-040** | 3D 完整玩法循环、动态 VFX 与 3D 关卡工坊 | `ForgeGameplay3dDoc` / `Gameplay3dRuntime`（能量水晶拾取、3D 巡卫/伤害/无敌帧、重生检查点、灯塔通关门、Victory/GameOver/`R` 重开）、3D 收集/受击/点亮爆发粒子与 SFX、Play 3D HUD、菜单触发 `3D Gameplay & Atmosphere Studio` | `SD-GAME3D-01` |
| **PLAN-041** | 生产级 3D 起始模板与一句话 AI 3D 流水线 | `builtin_game_3d_adventure_template`（`game-3d-adventure-mit`：含浮空石台/水晶/守卫/灯塔/渐变天空与双光源的原生 `view-3d` + `default.gameplay3d.json`）、升级 `VIEW3D_SYSTEM_PROMPT` 与中文标题/Slug 联动、Launcher 实时 3D Trial 摘要与离线/在线自修闭环 | `SD-AI3D-01` |
| **PLAN-042** | 独立 3D `.exe` 冷运行器与「SkyBeacon」实战验收 | `BundleGameplay3d` 同源打包、`forge-player.exe` `Scene3dBackend` 完整冷启动 3D 玩法循环（含 GLB+HUD+`WASD`/`Space`/`R`、`--input-script`/`--smoke-frames`/`--report`、`forge-player` 零禁用依赖）、中文+空格路径端到端打造 `skybeacon.exe` 通关并完成多张真机视觉截图审片 | `SD-SKYBEACON-01` |
