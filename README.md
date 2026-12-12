# AutoForge

**The Product Is the Editor.** 在使用中创造应用，在游玩中创造游戏。

基于 ACE / AGE 的 AI 可视化创作产品。V2 已完成设计和计划，尚无产品实现。旧auto-forge-legacy保留为只读研究来源，新仓不覆盖旧产品。

- [产品愿景](docs/design/product-vision.md)与[交互模型](docs/design/interaction-model.md)涵盖 App、2D 和 3D 从 Prompt 到原型及使用中创作的流程。
- [产品架构](docs/design/architecture.md)：普通Node源码为唯一业务真相，人工和Agent共用变更／校验／隔离真实预览／接受／保存撤销。
- [V2 路线图](docs/strategy/roadmap.md)说明 001 → 002 → 005 → 006 → 003 → 004 主线及 007 3D 创作、008 状态保留分支。
- [实施计划](docs/plans/README.md)包含八份草案，尚未启动实施。
- [AGE三路线统一strategy](../auto-lang/docs/design/strategy/age-m2-three-route-strategy.md)：生产UI替代、2D/3D增强及本产品的阶段依赖，不新增985/A前置。

复用现有Schema/Node、AutoUI组件、AGE renderer、ACE语言/ABI和SDK/输出链；不另造语言、控件库、编译器或渲染器。AV优先周转，AC与A2R输出按已交三波分别接入；模型提案不能直接写入工程或自报验收通过。
