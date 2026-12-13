# AutoForge

**The Product Is the Editor.** 在使用中创造应用，在游玩中创造游戏。

基于 ACE / AGE 的 AI 可视化创作产品。**第一波（PLAN-001 至 PLAN-008）核心底座与三端产物导出库已完成并归档**（5 个工作区 crate：`forge-project`、`forge-runtime`、`forge-agent`、`forge-app`、`forge-outputs` 与 [Studio Shell](apps/forge/src/front/app.at)，Windows x86_64 全量 49/49 测试通过；旧 `auto-forge-legacy` 仅作只读研究来源，不覆盖旧产品）。当前仍处于无头库 + 冷 DLL 产物验证阶段；**第二波（PLAN-009 至 PLAN-014）** 聚焦桌面端可执行产品 `auto-forge.exe`、底座合流、原生 GPU 3D 视口与独立 `.exe` 发布封装。

- [产品愿景](docs/design/product-vision.md)与[交互模型](docs/design/interaction-model.md)涵盖 App、2D 和 3D 从 Prompt 到原型及使用中创作的流程。
- [产品架构](docs/design/architecture.md)：普通 Node 源码为唯一业务真相，人工和 Agent 共用变更／校验／隔离真实预览／接受／保存撤销。
- [V2 路线图](docs/strategy/roadmap.md)记录 **第一波（001–008）完整度核验与真实缺口**，以及 **第二波（009–014）** 执行路线。
- [实施计划](docs/plans/README.md)与[规范目录](docs/specs/product-acceptance.md)：第一波 001–008 已全部归档并沉淀 9 份规范。
- [AGE 三路线统一策略](../auto-lang/docs/design/strategy/age-m2-three-route-strategy.md)：生产 UI 替代、2D/3D 增强及本产品的阶段依赖，不新增 985/A 前置。

复用现有 Schema/Node、AutoUI 组件、AGE renderer、ACE 语言/ABI 和 SDK/输出链；不另造语言、控件库、编译器或渲染器。AV 优先周转，AC 与 A2R 输出按已交三波分别接入；模型提案不能直接写入工程或自报验收通过。
