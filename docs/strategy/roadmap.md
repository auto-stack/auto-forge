# AutoForge V2 创作与交付路线

2026-12-19 · **第一至第六波（001–047）已合入本地 `main` 并归档**（Windows x86_64）。产品行为见[交互模型](../design/interaction-model.md)，接口见[架构](../design/architecture.md)，任务进度以[各计划](../plans/README.md)为准。编号代表身份，实施遵循下表依赖。

## 第一波执行顺序（001–008 · 已完成）

`001 → 002 → 005 → 006 → 003 → 004（AC → A2R）`。006 后分出 007，001 后分出 008。

| 计划 | 最小前置 | 交付实证状态 |
|---|---|---|
| [001](../plans/archive/001-age-project-and-visual-edit-session.md) 产品内编辑 | M2A-08、980 所用 AV 控件与 981 源、Schema、事件和预览端口 | 真实 AV 选中 UI / 2D、三模式互斥、手工编辑保存/撤销/重开（**已交付 AV**） |
| [002](../plans/archive/002-agent-proposals-preview-and-observed-apply.md) 上下文 Agent | 001、可用模型配置 | 指向实例、澄清范围、真模型 HTTPS SSE 提案 `AddTwo`、纠错与取消恢复（**已交付 AV**） |
| [005](../plans/archive/005-prompt-to-prototype.md) 首个原型 | 002 | 空工程输入 Prompt、App/2D/3D 入口交付可操作原型与首次交互耗时统计（**已交付 AV**） |
| [006](../plans/archive/006-progressive-creation.md) 渐进创作 | 005 | `CreationSlot` 待创作引导、试用、绑定、重开撤销、`.forge/memory.json` 隔离（**已交付 AV**） |
| [003](../plans/archive/003-app-and-game-av-creation-journeys.md) App / 2D | 006、UI058 与 AG023 所用 AV 能力 | 笔记 App、山村 2D 任务、`topdown-2d` 回归、`forge.source-package/1` 与 `FORGE-AV-CREATOR/1`（**已交付 AV**） |
| [007](../plans/archive/007-age-3d-interactive-creation.md) 3D 创作 | 006、AGE 3D AV 场景、拾取及实例映射 | 黄昏海岛双灯塔、相机移动、`agp::render3d::raycast` 拾取、单实例语言/手工改值与照明（**已交付 3D AV**） |
| [008](../plans/archive/008-live-editing-and-state-preservation.md) 状态保留 | 001、所用运行态读写和资源生命周期接口 | 兼容分类、`open_session` 原生播种保留“甲乙”/坐标/任务/视角、不兼容显式重置、代次与帧栅栏释放（**已交付 AV 状态保留与代次管理**） |
| [004](../plans/archive/004-ac-and-a2r-product-output-integration.md) 产品输出 | 003、978 和对应 G2 域接口。AC 用 UI-W2，A2R 另需 AC 已交与 UI-W3 | 同源导出冷环境 AC/A2R 原生 DLL、`FORGE-AC-OUTPUT/1` 与 `FORGE-OUTPUTS-3/1`（**已交付 AC + A2R，Windows x86_64**） |

## 范围和并行约束

- 001 持有输入分派和源定位，002 持有模型与变更协议，005 持有新建页和初始工程，006 持有入口状态与记忆。003、007 分别接入 2D 与 3D 内容。共享接口变更先由对应计划交付。
- 003 与 007 可在 006 后按不同场景模块并行，008 可在 001 后独立验证。涉及同一宿主、入口注册、共享清单或真实 GPU 窗口时顺序接入并复验。008 未交的修改明确 Stop/Run。
- 004 不等 007、008。FORGE-AC-OUTPUT/1 只覆盖 AC，FORGE-OUTPUTS-3/1 的三端指 AV、AC、A2R。3D 原生输出是 007 及域后端就绪后的候选扩展，不计入当前 004 完成条件。
- [AGE 三路线](../../../auto-lang/docs/design/strategy/age-m2-three-route-strategy.md)已记录 M2A-08 和 UI 三波签收。使用前按实际版本核所需字段，缺口交对应维护方。不重开已归档引擎计划，不把 Forge 加为 985/A、AG031 或通用组件的前置。只在真实交付时更新支持范围。

---

## 第一波（001–008）完整度核验结论

第一波已验证 **5 个无头 Rust 核心 crate + Studio `.at` 源 + 9 份规范** 的完整性（Windows x86_64 49/49 测试全绿），但距离设计文档中的 **“最终桌面创作产品”** 仍有以下 **6 项明确缺口**：

1. **尚无独立可运行的桌面 Studio 可执行程序（`auto-forge.exe`）**：当前所有测试均通过 Rust API 无头驱动；工作区尚无 `[[bin]]` 二进制把 `apps/forge/src/front/app.at` 接入真实 `winit` + `wgpu` + `IcedSurface` + `PortalQuadPipeline` 桌面窗口与真实鼠标/键盘输入。
2. **三大能力尚未合流至统一主会话 `ForgeAppSession`**：`LiveEditSession`（008）、`World3dSession`（007）与 `forge-outputs`（004）目前各自通过公开接口工作，`ForgeAppSession`（001）自身在接受编辑时仍走 `restart_live_session()` 全重启，且 `app.at` 尚未挂载 3D 视口、热更新确认弹窗与导出面板消息。
3. **2D / 3D 仍偏软件模拟观测，尚未直连 `view-3d` 原生 GPU 渲染**：`preview.rs` 的 `Scene2D` 使用软件帧缓冲哈希，3D 使用 `widget App` 模型字段驱动 `agp::render3d::raycast`，尚未解析原生 `view-3d` 节点并驱动 `LightingEnvSession` / `MeshPipeline` GPU 实时画面。
4. **冷产物只停在 DLL 运行器层，缺乏“开箱即跑 `.exe`”独立封装**：`forge-outputs` 已交付真实 `ac.mod` 与 `rustc cdylib` 原生 DLL 及冷运行器，但终端用户还不能直接打包出单目录可双击启动的 `App.exe` / `Game.exe`。
5. **多文件工程、集合/规则作用域与资产工作台偏单文件骨架**：多文件重命名/跨模块 `CreationSlot` 绑定、UI 对「单实例 / 集合批量 / 今后生成规则」三级作用域确认、以及外部 PNG/GLB/Audio 资产的图形化导入浏览工作台尚待补齐。
6. **3D 原生导出与跨平台后端仍为 `NOT_RUN`**：`FORGE-OUTPUTS-3/1` 仅实证了 Windows x86_64 的 App 与 2D Topdown；3D 原生（AC `Wave2Module` / A2R `Wave3Module`）及 Linux / macOS / Web / Mobile 平台出口尚未实施。

---

## 第二波（Wave 2 · 009–014）建议路线与执行顺序

建议第二波执行顺序：`009 → 010 → 011 / 012 → 013 → 014`。

| 候选计划 | 最小前置 | 核心交付目标与验收重点 |
|---|---|---|
| **PLAN-009** · Unified Live Session & Cross-Crate Wiring | 第一波 `001`、`004`、`007`、`008` | **已完成并合入 `main`**（`53/53` 全绿，`ForgeAppSession` 合流 `LiveEditSession`、`World3dSession` 与 `forge-outputs` 门禁导出，见 [009](../plans/archive/009-unified-live-session-and-cross-crate-wiring.md)） |
| **PLAN-010** · Desktop Studio Executable & Real GPU Composition | `PLAN-009`、`auto-ui` (`winit`/`wgpu`/`IcedSurface`/`PortalQuadPipeline`) | **已完成并合入 `main`**（`57/57` 全绿，`crates/forge-studio` 交付 `auto-forge.exe` 真 GPU 合成、`--smoke-frames` 截图回归与单接收者输入路由，见 [010](../plans/archive/010-desktop-studio-executable-and-gpu-composition.md)） |
| **PLAN-011** · Native AGE `view-3d` & Real GPU 3D Viewport | `PLAN-010`、`auto-ui` (`LightingEnvSession`/`MeshPipeline`) | **已完成并合入 `main`**（`62/62` 全绿，`ProjectProfileKind::View3d` + `view3d_gpu.rs` 真 `wgpu` 3D 光照渲染、同帧 `raycast` 拾取与 `auto-forge.exe` 3D 视口接入，见 [011](../plans/archive/011-native-view3d-and-gpu-3d-viewport.md)） |
| **PLAN-012** · Standalone Distributable `.exe` Product Bundler | `PLAN-009`（可与 `011` 并行） | **已完成并合入 `main`**（`66/66` 全绿，`crates/forge-player` 零创作/Agent 依赖并通过 `cargo tree` 审计，`forge.standalone-bundle/1` 打包 AC/A2R 独立 `.exe` 目录且通过中文+空格隔离冷启动，见 [012](../plans/archive/012-standalone-distributable-exe-bundler.md)） |
| **PLAN-013** · Multi-File Projects, Collection/Rule Scope & Asset Workbench | `PLAN-010` | **已完成并合入 `main`**（`70/70` 全绿，`forge-project::refactor` 多文件引用图与原子跨文件重命名、`TargetScope::GeneratorRule` 三级作用域确认、与 `forge-app::assets` 授权资产热更新工作台，见 [013](../plans/archive/013-multifile-projects-scope-and-asset-workbench.md)） |
| **PLAN-014** · 3D Native Outputs (AC/A2R) & Experience Telemetry | `PLAN-011`、`PLAN-012`、`auto-ui` `Wave2Module`/`Wave3Module` | **已完成并合入 `main`**（`74/74` 全绿，`ProductShape::Scene3d` 原生 AC/A2R 冷输出、`compare_png` AV/AC/A2R 像素零差异对比、以及 `forge-app::telemetry` 体验耗时基线与失败采样，见 [014](../plans/archive/014-3d-native-outputs-and-telemetry.md)） |

> **第三波（Wave 3 · 015–019 · Windows 桌面完整创作体验）**：`015 → 016 → 017 / 018 → 019` — **已全部实施、复审、归档并合入 `main`**。
>
> | 候选计划 | 最小前置 | 核心交付目标与验收重点 |
> |---|---|---|
> | **PLAN-015** · Desktop Launcher & Prompt-to-Prototype UI | `PLAN-010`、`PLAN-011` | **已完成并合入 `main`**（`78/78` 全绿，`auto-forge.exe` 无参启动 Launcher、App/2D/3D Prompt 新建、最近工程异构切换释放、`winit` 键盘转发与隔离本地设置，见 [015](../plans/archive/015-desktop-launcher-and-prompt-to-prototype-ui.md)） |
> | **PLAN-016** · Interactive AI Bar, Editable Inspector & Scope Dialogs | `PLAN-015`、`PLAN-013` | **已完成并合入 `main`**（`84/84` 全绿，`StudioOverlayUi` 升级为可编辑 Inspector 表单、`Ctrl+Z`/`Ctrl+Y`、底部 AI Prompt/Diff 预览栏、`ScopeCoordinator` 三级确认弹窗、`CreationSlot` 引导与 `Play` 模式严格隔离，见 [016](../plans/archive/016-interactive-ai-bar-editable-inspector-and-scope-dialogs.md)） |
> | **PLAN-017** · Live 2D Canvas & Interactive 3D Viewport | `PLAN-015`、`PLAN-011` | **已完成并合入 `main`**（`86/86` 全绿，`Canvas2dProgram` 真实着色 2D 画布/选中高亮与 `Play` 移动、`View3dGpuSession` 轨道/平移/缩放相机、选中高亮及同帧 `raycast` 同步，见 [017](../plans/archive/017-live-2d-canvas-and-interactive-3d-viewport.md)） |
> | **PLAN-018** · Multi-File Explorer & Asset Workbench UI | `PLAN-016`、`PLAN-013` | **已完成并合入 `main`**（可折叠左侧 Workbench 抽屉、多文件树（排除 `.forge/`）、跨文件重命名预览/应用/Undo、`AssetWorkbench` + `AssetGenerationManager` 导入热替换/撤销与错误内联诊断、与 `Play` 模式强制隐藏，见 [018](../plans/archive/018-multifile-explorer-and-asset-workbench-ui.md)） |
> | **PLAN-019** · Windowed Standalone `.exe` Player & One-Click Export | `PLAN-016`、`PLAN-017`、`PLAN-014` | **已完成并合入 `main`**（`forge-player.exe` 零创作依赖升级为 App/2D/`Scene3d` 真 GPU 窗口运行器 + `--smoke-frames`/`--verify`，`Studio` 交付 `Bundle .exe` 弹窗与门禁零写入拦截，见 [019](../plans/archive/019-windowed-standalone-player-and-one-click-export.md)） |
>
> **第 3.5 波（Wave 3.5 · 020–023 · Windows 桌面日常可用打磨）**：`020 → 021 → 022 → 023` — **已全部实施、复审、归档并合入 `main`**。打通真窗口指针分流与点选、异步不卡顿任务流与启动页完整体验、富控件/2D精灵/音频/3D交互、以及源码编辑/诊断/层级/作用域/记忆/系统文件框高阶工作台。
>
> | 候选计划 | 最小前置 | 核心交付目标与验收重点 |
> |---|---|---|
> | **PLAN-020** · Windowed Pointer Routing & Toolbar Cleanup | `PLAN-017`、`PLAN-019` | **已完成并合入 `main`**（`forge-studio` `26/26` 全绿，`WindowedStudioApp` + `StudioCompositor::route_window_left_click` 严格单接收者分流、2D/3D/App 拾取与 `Export AC`/`A2R` 收口，见 [020](../plans/archive/020-windowed-pointer-routing-and-toolbar-cleanup.md)） |
> | **PLAN-021** · Async Background Jobs & Launcher Flow | `PLAN-015`、`PLAN-020` | **已完成并合入 `main`**（`forge-studio` 全绿 / `plan021_async_launcher` `4/4` 通过，`BackgroundJobManager` 8 MB 后台线程 + 流式进展 + 真 `CancelToken`、Launcher 打开任意工程及试玩确认流，见 [021](../plans/archive/021-async-background-jobs-and-launcher-workflow.md)） |
> | **PLAN-022** · Rich Product Rendering, Sprites, Audio & 3D Player | `PLAN-019`、`PLAN-020` | **已完成并合入 `main`**（`forge-studio` `33/33` / `forge-outputs` `20/20` / `forge-runtime` `10/10` 全绿，`view_tree` 富控件、PNG 精灵绘制与 `discover_2d_components` 泛化、`AudioEngine` 试听与 `MockBackend`、`forge-player` `--send`/3D 轨道相机交互，见 [022](../plans/archive/022-rich-product-rendering-sprites-audio-and-3d-player.md)） |
> | **PLAN-023** · Creator Power Panels & Native File Dialogs | `PLAN-018`、`PLAN-020`、`PLAN-021` | **已完成并合入 `main`**（`forge-studio` `37/37` / `plan023_creator_panels` `4/4` 全绿，`file_dialog.rs` Windows 原生文件/目录框、多行 `.at` 源码编辑器 + 错源前门 + 诊断跳转 + `Undo`、UI/2D/3D 层级大纲与高亮联动、`ai-scope-*` 确认门与 `.forge/memory.json` 管理，见 [023](../plans/archive/023-creator-power-panels-editor-diagnostics-hierarchy-memory.md)） |
>
> **第 3.6 波（Wave 3.6 · 024–026 · 交互Gizmo/编辑器增强、glTF 3D资产与实机全流程走查）**：按 `024 (2) → 025 (3) → 026 (1)` 顺序执行 — **已全部实施、复审、归档并合入 `main`**。
>
> | 候选计划 | 最小前置 | 核心交付目标与验收重点 |
> |---|---|---|
> | **PLAN-024** · Interactive 2D/3D Gizmos & Enhanced Editor | `PLAN-020`、`PLAN-023` | **已完成并合入 `main`**（`plan024_gizmos_and_editor` `4/4` 全绿，2D/3D 画布 X/Y/Z 轴可视 Gizmo 直接拖拽提交 `SetTuple2`/`SetTuple3` + Undo、Auto `.at` 语法高亮、行号/报错边栏与一键 Ask AI 修诊断，见 [024](../plans/archive/024-interactive-gizmos-and-enhanced-source-editor.md)） |
> | **PLAN-025** · glTF/GLB 3D Asset Import & PBR Rendering | `PLAN-018`、`PLAN-024` | **已完成并合入 `main`**（`plan025_gltf_3d_assets` `2/2` / `plan025_gltf_player` `1/1` 全绿，`.glb`/`.gltf` 校验导入、`Insert 3D`、`View3dGpuSession` PBR 纹理渲染拾取与 `forge-player.exe` 独立冷运行，`forge-player` 零禁用依赖，见 [025](../plans/archive/025-gltf-glb-3d-asset-import-and-pbr-rendering.md)） |
> | **PLAN-026** · Real-Machine E2E & UX Polish | `PLAN-024`、`PLAN-025` | **已完成并合入 `main`**（`plan026_real_e2e_polish` `3/3` 全绿，真实二进制 `auto-forge.exe`/`forge-player.exe` App/2D/3D 全截图视觉走查、暗色输入/语法可读性、App 顶栏防遮挡、3D PBR Gizmo 比例、`Ctrl+S`/`Escape` 与 AI 失败保留 Prompt 打磨，见 [026](../plans/archive/026-real-e2e-walkthrough-and-ux-polish.md)） |
>
> **第 3.7 波（Wave 3.7 · 027 · AutoUI 样式与主题体系正式接入）**：**已实施、复审、归档并合入 `main`**。
>
> | 候选计划 | 最小前置 | 核心交付目标与验收重点 |
> |---|---|---|
> | **PLAN-027** · AutoUI Style & Theme System Integration | `PLAN-024`、`PLAN-026` | **已完成并合入 `main`**（`plan027_autoui_theme` `3/3` 全绿，`auto-ui-compiler` Design Tokens 单源驱动 Studio `stella`/`Auto`/`Solarized`/`scaffold`/`zinc` 与 Product/`forge-player` `StyleClass` 渲染、`srgb_rgb8` `Rgba8UnormSrgb` 色彩校准与 `SD-THEME-01` 规范沉淀，`forge-player` 零禁用依赖，见 [027](../plans/archive/027-autoui-style-and-theme-system.md)） |
>
> **第 3.8 波（Wave 3.8 · 028 · 极简默认首屏与菜单配置弹窗）**：**已实施、复审、归档并合入 `main`**。
>
> | 候选计划 | 最小前置 | 核心交付目标与验收重点 |
> |---|---|---|
> | **PLAN-028** · Minimalist Default Launcher & Menu-Driven Config Windows | `PLAN-026`、`PLAN-027` | **已完成并合入 `main`**（`plan028_minimal_ui` `3/3` 全绿，启动页默认仅保留三选一与 Prompt 输入，Studio 默认收起工作台与检查器，设置/项目/导出等配置收口至菜单弹窗并沉淀 `SD-MINUI-01` 规范，见 [028](../plans/archive/028-minimalist-default-ui-and-menu-modals.md)） |
>
> **第四波（Wave 4 · 029–034 · Godot 级创作工坊与实用 App 完整能力）**：按 `029 → 030 → 031 → 032 → 033 → 034` 顺序实施 — **已全部实施、复审、归档并合入 `main`**，设计见 [Wave 4 设计](../design/wave4-game-and-app-studios.md)。
>
> | 候选计划 | 最小前置 | 核心交付目标与验收重点 |
> |---|---|---|
> | **PLAN-029** · 2D Real-Time Loop, Physics & TileMap/AutoTile Studio | `PLAN-022`、`PLAN-024`、`PLAN-028` | **已完成并合入 `main`**（`plan029_tilemap_and_play_loop` `3/3` 全绿，`60fps` 固定步长与按键集 `Play2dWorld`、`TileSet Studio` 弹窗、画布内嵌 Brush/`Blob47` AutoTile 工具条、冷包 `BundleTileMap2d`/`forge-player.exe` 同源碰撞及 `SD-TILE2D-01` 规范沉淀，见 [029](../plans/archive/029-2d-realtime-loop-physics-and-tilemap-studio.md)） |
> | **PLAN-030** · Sprite Animation Previewer & AI Keyframe Generator | `PLAN-029` | **已完成并合入 `main`**（`plan030_sprite_anim` `3/3` 全绿，`SpriteAnimGraph` 多向镜像与 `AnimNotify`、`Sprite Anim Studio` 洋葱皮/倍速预览器、`KeyframeGenPort` 关键帧合成与冷包 `BundleSpriteAnim2d`/`forge-player.exe` 同源渲染，沉淀 `SD-ANIM2D-01`，见 [030](../plans/archive/030-sprite-animation-previewer-and-ai-keyframe-gen.md)） |
> | **PLAN-031** · Character Foundry & Wardrobe/Gear Studio | `PLAN-030` | **已完成并合入 `main`**（`plan031_character_gear` `3/3` 全绿，`PaperDollRig` 多层纸娃娃合成与 `ItemRegistry` 装备绑定、`Character Foundry` Seed 随机/批量 NPC 生成、`Wardrobe & Gear Studio` 槽位换装/调色/属性与冷包 `BundleCharacter2d`/`forge-player.exe` 同源渲染，沉淀 `SD-CHAR2D-01`，见 [031](../plans/archive/031-character-foundry-and-wardrobe-gear-studio.md)） |
> | **PLAN-032** · Skeleton, Skinning & IK Editor | `PLAN-031` | **已完成并合入 `main`**（`plan032_skeleton_skinning` `3/3` 全绿，`Skeleton2d` 层级树、`SkeletonMeshDeformer2d` 线性混合蒙皮热力图涂刷、`TwoBone`/`FABRIK`/`CCD` 2D/3D IK 与关键帧烘焙精灵帧、冷包 `BundleRig2d`/`forge-player.exe` 同源渲染，沉淀 `SD-RIG-01`，见 [032](../plans/archive/032-skeleton-skinning-and-ik-editor.md)） |
> | **PLAN-033** · FX, 2D Lighting, InputMap & Play Debug Overlay | `PLAN-029` | **已完成并合入 `main`**（`plan033_fx_and_debug` `3/3` 全绿，`ParticleEmitter2d` + `DayNightCurve2D`/`PointLight2d` `FX & Lighting Studio`、`InputMap` 动作重绑定 + `AudioEngine` SFX 事件触发、`F3` Play Debug 叠层、冷包 `BundleFxConfig2d`/`forge-player --debug-overlay` 同源运行与 `SD-FXDBG-01` 规范沉淀，见 [033](../plans/archive/033-fx-lighting-inputmap-and-play-debug-overlay.md)） |
> | **PLAN-034** · Production App Controls, Lists & Persistence | `PLAN-027`、`PLAN-028` | **已完成并合入 `main`**（`plan034_app_controls_persistence` `2/2` 全绿，`VerifiedWidgetElement` + `BundleWidgetNode` 扩展 `scrollable`/`tabs`/`page`/`checkbox`/`switch`/`select`/`slider`/`progress`/`image`/`if`/`for`、`AppDataStore` `app_data.json` KV/列表持久化、TaskFlow 待办清单 Studio 与 `forge-player.exe` 冷启动跨进程同源验证与 `SD-APPUI-01` 规范沉淀，见 [034](../plans/archive/034-production-app-controls-lists-and-persistence.md)） |
>
> **第 4.5 波（Wave 4.5 · 035–038 · 真实成品实战与 AI 生成 Windows 体验收官）**：按 `035 → 036 → 037 → 038` 顺序实施 — **已全部实施、复审、归档并合入 `main`**，设计见 [Wave 4.5 设计](../design/wave4_5-real-products-and-ai-polish.md)。
>
> | 候选计划 | 最小前置 | 核心交付目标与验收重点 |
> |---|---|---|
> | **PLAN-035** · One-Sentence AI Pipeline, Wave 4 DSL & Async Self-Repair | `PLAN-028`、`PLAN-033`、`PLAN-034` | **已完成并合入 `main`**（`plan035_ai_pipeline` `4/4` 全绿 + 真实 LLM 一句话生成 `FocusBuddy` 在线烟测通过，`SD-AIPIPE-01` 规范沉淀，见 [035](../plans/archive/035-one-sentence-ai-pipeline-wave4-dsl-and-async-repair.md)） |
> | **PLAN-036** · Real 2D Gameplay Loop & TorchKeep Showcase | `PLAN-029`、`PLAN-031`、`PLAN-033`、`PLAN-035` | **已完成并合入 `main`**（`plan036_torchkeep_2d_showcase` `2/2` 与 `forge-runtime` `13/13` 全绿，`Gameplay2dRuntime` + `BundleGameplay2d` + 冷启动 `torchkeep.exe` 同源收集通关、4 张实机视觉核验、`topdown_source_pairs` `file_stem` 修复与 `SD-GAME2D-01` 规范沉淀，见 [036](../plans/archive/036-real-2d-game-loop-and-torchkeep-showcase.md)） |
> | **PLAN-037** · Real Desktop App Timers, Ergonomics & FocusFlow Showcase | `PLAN-034`、`PLAN-035` | **已完成并合入 `main`**（`plan037_focusflow_app_showcase` `2/2` 与 `forge-runtime` `14/14` 全绿，`AppTimerState` + `on_submit` + 关键词/标签多维过滤 + `BundleUiPresentation` 窗口标题/图标继承 + 冷启动 `focusflow.exe` 跨重启持久化与 `SD-APPFLOW-01` 规范沉淀，见 [037](../plans/archive/037-real-desktop-app-timers-ergonomics-and-focusflow-showcase.md)） |
> | **PLAN-038** · Windows UX Polish, CJK Hardening & Real Acceptance | `PLAN-036`、`PLAN-037` | **已完成并合入 `main`**（`plan038_windows_acceptance` `2/2` 与 6 套 Studio E2E 回归全绿，移除 Launcher 调试串优化 Trial 摘要、断网/缺 Key 引导、中文 CJK 与含中文/空格路径 ASCII 中转加固、`F5`/`F3`/`Ctrl+S`/`Esc` 快捷键与 `1024x700`/`1600x960` 多分辨率布局、导出“打开目录”与自检状态、5 张实机视觉验收及 `SD-WINUX-01` 规范沉淀，见 [038](../plans/archive/038-windows-ux-polish-cjk-hardening-and-real-acceptance.md)） |
>
> **第五波（Wave 5 · 039–042 · 3D 真实游戏闭环与「SkyBeacon」实战成品）**：按 `039 → 040 → 041 → 042` 顺序实施 — **已全部实施、复审、归档并合入 `main`**，设计见 [Wave 5 设计](../design/wave5-3d-gameplay-and-showcase.md)。
>
> | 候选计划 | 最小前置 | 核心交付目标与验收重点 |
> |---|---|---|
> | **PLAN-039** · 3D Character Controller, AABB Physics & Follow Camera | `PLAN-017`、`PLAN-024`、`PLAN-038` | **已完成并合入 `main`**（`plan039_3d_physics_and_camera` `2/2` 与 `forge-runtime` `16/16` 全绿，`Play3dWorld` 60fps 重力/跳跃/AABB 滑动碰撞/坠落复位、`View3dGpuSession` 动态主角实例叠层与第三人称跟随相机、`SD-PHYS3D-01` 规范沉淀，见 [039](../plans/archive/039-3d-character-controller-aabb-physics-and-follow-camera.md)） |
> | **PLAN-040** · 3D Gameplay Loop, Dynamic VFX & 3D Level Studio | `PLAN-033`、`PLAN-039` | **已完成并合入 `main`**（`plan040_3d_gameplay_and_studio` `2/2` 与 `forge-runtime` `17/17` 全绿，`ForgeGameplay3dDoc`/`Gameplay3dRuntime` 水晶收集/巡卫伤害/灯塔通关/`R` 重开、3D 粒子爆发与 SFX、3D Play HUD 与菜单驱动「3D Gameplay & Atmosphere Studio」及 `SD-GAME3D-01` 规范沉淀，见 [040](../plans/archive/040-3d-gameplay-loop-vfx-and-level-studio.md)） |
> | **PLAN-041** · Production 3D Starter & One-Sentence 3D AI Pipeline | `PLAN-035`、`PLAN-040` | **已完成并合入 `main`**（`plan041_3d_ai_pipeline` `2/2` 与 `plan015`/`plan035`/`plan040` 回归全绿，生产级 `game-3d-adventure-mit` 模板、升级 `VIEW3D_SYSTEM_PROMPT`、Launcher 中文一句话 3D Trial 与后台自修、AI Bar 增量热重载 `view-3d` 与关卡配置及 `SD-AI3D-01` 规范沉淀，见 [041](../plans/archive/041-production-3d-starter-and-one-sentence-3d-ai-pipeline.md)） |
> | **PLAN-042** · Cold 3D Player Export & SkyBeacon Showcase | `PLAN-025`、`PLAN-038`、`PLAN-041` | **已完成并合入 `main`**（`plan042_skybeacon_3d_showcase` `1/1` 与 App/2D/3D 三栖回归全绿，`BundleGameplay3d` 同源打包、`forge-player.exe` 零禁用依赖冷启动 3D 玩法与脚本验证、端到端打造 `skybeacon.exe` 于中文+空格路径收集通关并逐张截图核验、`SD-SKYBEACON-01` 规范沉淀，见 [042](../plans/archive/042-cold-3d-player-export-and-skybeacon-showcase.md)） |
>
## 第六波 · 发布保护与产品内编辑（043–047 · 已完成）

2026-12-19 按 043 → 044 → 045 → 046 → 047 依次交付，主线提交 `c199153ee7f9`。打开项目默认只呈现产品，显式选中后才显示目标相关工具，普通业务操作不被编辑器截获。历史波次的结果沿用各自当时的范围。

| 计划 | 交付 | 状态 |
|---|---|---|
| [PLAN-043](../plans/archive/043-safe-publishing-and-data.md) | 导出安全、数据保护与 AI 授权 | completed 4/4 (archived) |
| [PLAN-044](../plans/archive/044-component-picking-and-input.md) | 真实组件拾取与统一输入路由 | completed 4/4 (archived) |
| [PLAN-045](../plans/archive/045-product-only-context-toolkit.md) | 纯产品默认界面与按需 Toolkit | completed 4/4 (archived) |
| [PLAN-046](../plans/archive/046-clean-product-surfaces.md) | App、2D、3D 视觉统一与独立运行体验 | completed 4/4 (archived) |
| [PLAN-047](../plans/archive/047-incremental-render-and-modules.md) | 增量渲染、性能优化与模块拆分 | completed 4/4 (archived) |

第六波实施规范包括[发布与数据保护](../specs/safe-publishing-and-data.md)、[点选与输入](../specs/component-picking-and-input.md)、[按需工具](../specs/product-only-context-toolkit.md)、[独立产品画面](../specs/clean-product-surfaces.md)和[增量渲染](../specs/incremental-render-and-modules.md)。五项已完成[独立终审](../reviews/043-047-final.md)和[全量回归](../reports/043-047-regression.md)。259 项本地和 11 项真实模型均通过。见[交付报告与界面截图](../reports/043-047-delivery.md)。
