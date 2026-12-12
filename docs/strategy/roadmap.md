# AutoForge V2 创作与交付路线

2026-12-13 · 全部处于规划阶段。产品行为见[交互模型](../design/interaction-model.md)，接口见[架构](../design/architecture.md)，任务进度以[各计划](../plans/README.md)为准。编号代表身份，实施遵循下表依赖。

## 执行顺序

`001 → 002 → 005 → 006 → 003 → 004（AC → A2R）`。006 后分出 007，001 后分出 008。

| 计划 | 最小前置 | 交付时应能观察到 |
|---|---|---|
| [001](../plans/archive/001-age-project-and-visual-edit-session.md) 产品内编辑 | M2A-08、980 所用 AV 控件与 981 源、Schema、事件和预览端口 | 真实运行中选择 UI / 2D 对象，三模式互斥，手动编辑保存、撤销与重开（已交付 AV） |
| [002](../plans/archive/002-agent-proposals-preview-and-observed-apply.md) 上下文 Agent | 001、可用模型配置 | 指向正确实例，澄清范围、生成、验证、纠错，真实模型 AddTwo 及取消恢复（已交付 AV） |
| [005](../plans/archive/005-prompt-to-prototype.md) 首个原型 | 002 | 从空工程输入想法，三类入口交付可操作 App 或游戏首页，测量首次交互（已交付 AV） |
| [006](../plans/archive/006-progressive-creation.md) 渐进创作 | 005 | 待创作入口提问、试用、绑定、重开与撤销，记忆按工程隔离（已交付 AV） |
| [003](../plans/archive/003-app-and-game-av-creation-journeys.md) App / 2D | 006、UI058 与 AG023 所用 AV 能力 | 从零创建笔记 App 和村庄游戏，验证真实任务及旧回归，交源包与 FORGE-AV-CREATOR/1（已交付 AV） |
| [007](../plans/archive/007-age-3d-interactive-creation.md) 3D 创作 | 006、AGE 3D AV 场景、拾取及实例映射 | 从首页创建首场景、移动、选择、语言修改、重开，独立记录 3D AV 范围（已交付 3D AV） |
| [008](../plans/archive/008-live-editing-and-state-preservation.md) 状态保留 | 001、所用运行态读写和资源生命周期接口 | 兼容更新保持业务状态，不兼容更新可拒绝或重启，失败回退可验证（已交付 AV 状态保留与代次管理） |
| [004](../plans/archive/004-ac-and-a2r-product-output-integration.md) 产品输出 | 003、978 和对应 G2 域接口。AC 用 UI-W2，A2R 另需 AC 已交与 UI-W3 | App / 2D 生成工程和原回归在无创作环境下实际运行，分别验 AC 与 A2R（已交付 AC + A2R，Windows x86_64） |

## 范围和并行约束

- 001 持有输入分派和源定位，002 持有模型与变更协议，005 持有新建页和初始工程，006 持有入口状态与记忆。003、007 分别接入 2D 与 3D 内容。共享接口变更先由对应计划交付。
- 003 与 007 可在 006 后按不同场景模块并行，008 可在 001 后独立验证。涉及同一宿主、入口注册、共享清单或真实 GPU 窗口时顺序接入并复验。008 未交的修改明确 Stop/Run。
- 004 不等 007、008。FORGE-AC-OUTPUT/1 只覆盖 AC，FORGE-OUTPUTS-3/1 的三端指 AV、AC、A2R。3D 原生输出是 007 及域后端就绪后的候选扩展，不计入当前 004 完成条件。
- [AGE 三路线](../../../auto-lang/docs/design/strategy/age-m2-three-route-strategy.md)已记录 M2A-08 和 UI 三波签收。使用前按实际版本核所需字段，缺口交对应维护方。不重开已归档引擎计划，不把 Forge 加为 985/A、AG031 或通用组件的前置。只在真实交付时更新支持范围。
