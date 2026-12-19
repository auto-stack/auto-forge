# AutoForge

**The Product Is the Editor.** 在使用中创造应用，在游玩中创造游戏。

AutoForge 是基于 ACE / AGE 的桌面创作工具，支持 App、2D 游戏、3D 场景和独立 Player。主程序为 `auto-forge.exe`。

打开工程后，默认只显示产品。点击静态内容或场景对象可打开就近的工具。按钮、输入框等控件照常响应操作，按住 Alt 单击或右击即可选中编辑。Esc 或点击空白收起工具，F10、Ctrl+K 或右击空白可打开全局命令。F5 切换游玩，F3 查看诊断。

- [界面设计与实拍](docs/design/forge-ui/README.md)展示启动器、App、2D、3D、按需工具和专业编辑器。
- [路线图](docs/strategy/roadmap.md)和[计划索引](docs/plans/README.md)记录 PLAN-043 至 PLAN-047 及各阶段验收进度。
- [组件点选](docs/specs/component-picking-and-input.md)、[按需工具](docs/specs/product-only-context-toolkit.md)和[独立运行](docs/specs/clean-product-surfaces.md)说明当前界面、交互和交付边界。
- [产品愿景](docs/design/product-vision.md)与[交互模型](docs/design/interaction-model.md)涵盖 App、2D 和 3D 从 Prompt 到原型及使用中创作的流程。
- [产品架构](docs/design/architecture.md)：普通 Node 源码为唯一业务真相，人工和 Agent 共用变更／校验／隔离真实预览／接受／保存撤销。
- [AGE 三路线统一策略](../auto-lang/docs/design/strategy/age-m2-three-route-strategy.md)：生产 UI 替代、2D/3D 增强及本产品的阶段依赖，不新增 985/A 前置。

复用现有 Schema/Node、AutoUI 组件、AGE renderer、ACE 语言/ABI 和 SDK/输出链；不另造语言、控件库、编译器或渲染器。AV 优先周转，AC 与 A2R 输出按已交三波分别接入；模型提案不能直接写入工程或自报验收通过。
