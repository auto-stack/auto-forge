# AutoForge V2 · Wave 4 游戏与生产级 App 工坊架构设计

> 2026-12-15 · 在 `PLAN-028` 完成“极简默认首屏 + 菜单按需配置”收口后，Wave 4（`PLAN-029`–`PLAN-034`）围绕“把 `agp` 引擎已实现的核心子系统接入 Studio 工坊与冷包运行器、同时用 AI 补齐 Godot 没有的创作工坊”推进，让 AutoForge 真正具备开发完整 2D/3D 游戏与实用 App 的能力。

## 1. 架构核心原则

1. **单源复用只读底座 `agp`**：
   - `forge-runtime` / `forge-studio` / `forge-player` 直接复用 `auto-ui` 仓 `autographics-prototype` (`agp`) 的公共类型与求解器：
     - 2D 地图与地形：`agp::render2d::{tileset::{TileSetV2, TerrainSetDef, AutoTileMode, TileDef}, autotile::{solve_cell, dirty_neighborhood}, tilemap}`；
     - 2D 连续物理与碰撞：`agp::physics2d::{world::{PhysicsWorld2d, BodySpec2d, ColliderShape2d, BodyKind2d}, character::{CharacterBody2d, CharacterBody2dConfig, MotionMode2d}}`；
     - 2D 动画与纸娃娃：`agp::render2d::anim2d::{SpriteAnimGraph, AnimClipDef, PaperDollRig, PaperDollSlot, FacingDir}`；
     - 2D 骨骼与 3D 蒙皮：`agp::render2d::skeleton2d::{Skeleton2d, Bone2d, TwoBoneIk2d, FabrikIk2d, CcdIk2d}`、`agp::render3d::{skinning, ik, keyframe_anim}`；
     - 道具与背包词条：`agp::gameplay2d::inventory::{ItemDef, ItemRegistry, ItemQuality, Container}`；
     - 粒子与光照：`agp::render2d::{particles2d, lighting2d}`、`agp::render3d::particles`。
   - `D:\autostack\auto-lang` 与 `D:\autostack\auto-ui` 保持严格只读。
2. **恪守 `SD-MINUI-01` 极简默认原则**：
   - 默认 Studio 不增加常驻复杂侧栏或冗余按钮。
   - 顶栏仅新增一个 `Studios` 菜单入口（`studio-studios-toggle`）及随上下文出现的浮动笔刷条；各专业工坊（TileSet 制作器、精灵动画工坊、捏脸/换装工坊、骨骼蒙皮编辑、FX/键位配置）均以居中弹窗或轻量画布工具条呈现，支持 `Escape` 一键关闭。
3. **预览与独立冷包同源（零禁用依赖）**：
   - 创作期地图、动画、角色装扮、装备与物理规则以纯净 JSON / PNG 资产保存在工程 `assets/`，通过 `StandaloneBundleManifest`（`product.json`）冻结进独立分发包。
   - `forge-player.exe` 不引入任何 `forge-*` / `ureq` / `auto-lang-cli`，独立运行时与 Studio `Play` 模式运行同一份 60fps 固定步长与渲染逻辑。

## 2. Wave 4 计划分解（`PLAN-029`–`PLAN-034`）

| 计划 | 聚焦能力 | 核心交付 | 规范 ID |
|---|---|---|---|
| **PLAN-029** | 2D 实时主循环、物理碰撞与 TileMap / AutoTile 工坊 | `60fps` 固定步长 + 按住键集 `Play2dWorld`（`PhysicsWorld2d` + `CharacterBody2d`）、TileSet 制作器弹窗、画布内嵌 Brush / AutoTile（`Blob47`/`Cardinal4`）/ Erase / Eyedrop 工具条与撤销持久化、`forge-player` 同源运行 | `SD-TILE2D-01` |
| **PLAN-030** | 动作预览器与 AI 精灵关键帧生成器 | SpriteSheet 切片、洋葱皮/倍速动作预览器、`SpriteAnimGraph` 编辑、基于人物图与文字描述的多关键帧 AI 动画序列生成 | `SD-ANIM2D-01` |
| **PLAN-031** | 人物捏脸随机生成器与衣物/装备工坊 | `PaperDollRig` 多层纸娃娃捏脸（滑块 + Seed 随机 + 批量生成）、按画风 AI 生成装备挂件、装备槽预览与 `ItemRegistry` 属性绑定 | `SD-CHAR2D-01` |
| **PLAN-032** | 2D/3D 骨骼层级、蒙皮绑定与 IK 编辑器 | `Skeleton2d` / 3D 关节可视树与拖拽、2D `TwoBone`/`FABRIK`/`CCD` IK 目标调试、顶点蒙皮权重编辑 | `SD-RIG-01` |
| **PLAN-033** | 粒子/2D光照调参、InputMap 与 Play 调试叠层 | 2D/3D 粒子发射器与 2D 光影面板、InputMap 按键映射配置、游戏事件→音频 SFX/BGM 绑定、Play 模式碰撞框/FPS 调试叠层 | `SD-FXDBG-01` |
| **PLAN-034** | 实用 App 动态控件、列表渲染与本地持久化 | `for` 动态列表与滚动容器、`if` 条件显隐、`image`/`checkbox`/`switch`/`select`/`textarea`、多页面导航与 JSON/SQLite 本地持久化在预览及冷包中的贯通 | `SD-APPUI-01` |
