# 第六波交付 · 发布保护与产品内编辑

2026-12-19 · PLAN-043–047 r1 共 20 个任务已完成，归档并推送至 `origin/main`。详见[计划索引](../plans/README.md)、[路线图](../strategy/roadmap.md)、[独立终审](../reviews/043-047-final.md)和[全量回归](043-047-regression.md)。

| 归档计划 | 交付内容 | 规范 |
| --- | --- | --- |
| [PLAN-043](../plans/archive/043-safe-publishing-and-data.md) | 绑定发布者，保护运行数据与素材许可，限定 AI 上下文、目标和确认范围 | [SD-SAFE-01](../specs/safe-publishing-and-data.md) |
| [PLAN-044](../plans/archive/044-component-picking-and-input.md) | 依据真实布局选取组件，按焦点与接收者分派输入 | [SD-PICK-01](../specs/component-picking-and-input.md) |
| [PLAN-045](../plans/archive/045-product-only-context-toolkit.md) | 默认只有产品，选中后按需展开属性、AI、2D 和 3D 工具 | [SD-TOOLKIT-01](../specs/product-only-context-toolkit.md) |
| [PLAN-046](../plans/archive/046-clean-product-surfaces.md) | 隐藏工程诊断，对齐 3D 时钟，验证两个后端的独立产物 | [SD-SURFACE-01](../specs/clean-product-surfaces.md) |
| [PLAN-047](../plans/archive/047-incremental-render-and-modules.md) | 按需重绘和刷新，持久化计时器，拆分产品面与工具模块 | [SD-PERF-01](../specs/incremental-render-and-modules.md) |

## 界面实测

打开项目时只有产品。普通按钮单击继续执行业务。用 Alt+单击或右击选中可操作控件，直接点选静态内容或场景对象。工具就近出现，进一步点击才展开属性或 AI。空白处单击或 Esc 收起。F10 打开项目命令，F5 进入 Play，F3 控制调试信息。

| 场景 | 默认 | 选中后 | 继续操作 |
| --- | --- | --- | --- |
| App | [仅产品](043-047/app-default.png) | [按钮工具](043-047/app-toolkit.png) | [属性面板](043-047/app-properties.png) |
| 2D | [仅场景](043-047/2d-default.png) | [精灵工具](043-047/2d-toolkit.png) | [独立 Player 动画](043-047/04-player-2d-animated-cold.png) |
| 3D | [仅场景](043-047/3d-default.png) | [关卡工具](043-047/3d-toolkit.png) | 位置输入保留三元组，非法值保持原稿 |

测试使用原生隐藏窗口、实际 GPU 渲染、注入的 winit 鼠标事件和宿主键盘处理函数。操作系统级键鼠自动化未可靠送达，未验证实体输入法。其他平台、用户设备功耗、直接升级无发布者收据的旧目录均不在通过范围内。

## 验收与交付记录

- 独立静态终审 `6613291e5f1255f9c4637f061412a7d832d6787b`。原始主线 `6a0d035dc7898936be5374356ef518cfbad2ffe2`。合入前检查工作树与链接，变基无重写，快进至 `c199153ee7f93d0cea8f56f3bd2fdda842790ccf`。规范、README 与交互模型共 14 个 Git 文件 SHA-256 与终审一致，代码及依赖清单无差异。
- 全量预构建 51.491 秒，程序构建 3.530 秒，本地 259 项通过，用时 376.767 秒。严格 Clippy、文档测试、格式、差异与依赖检查通过。所有新增项均小于 10 秒。
- 11 项真实模型分批通过。007 重试成功，035 连续遇到 120 秒读取超时，单独设置 300 秒总时限后用时 206.147 秒通过。默认时限未改，未增加自动重试。本次未发布安装包。
- 归档提交 `e42bde53d068daa5d8eadfc8364f90547ee0a4bd`。已核验 47 个归档、计划链接与第六波 20 项任务。主工作树保留在 `main`。分支 `codex/forge-043-047` 已安全删除。

## 远程同步与暂存清理

2026-12-19 执行 `git pull --rebase origin main`，主线无需变基。推送后通过 `git ls-remote` 确认远程 `main` 到达 `fd8965acd79636995c82101501a538911e151039`。

复核五个计划 §8 所列目录、文件清单与链接检查后，逐个删除 247 个临时文件，共 940,841,971 字节，并移除 21 个空目录。五个暂存路径均已确认不存在，`FORGE-043-047-SCRATCH` 登记已核销。保留仓库内的回归报告、8 张截图、同号其他仓库的材料及共享构建缓存。
