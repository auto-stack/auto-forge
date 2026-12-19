# AutoForge 界面设计与实现

[打开本地对照页](gallery.html)可切换 8 类场景和 26 张实拍，点击图片查看原图。另见[交互复审](../../reviews/forge-ui-refresh.md)和[回归记录](../../reports/forge-ui-refresh-regression.md)。

工作区默认只显示产品。选中可编辑的目标后，工具条出现在目标附近。点击属性或 AI 后再展开面板。使用 Esc、点空白或关闭按钮可回到产品。Play 模式隐藏编辑工具。

## 浏览设计与实拍

左列是用内置 imagegen 生成的概念图，右列是程序实际渲染的截图。概念图里的标题、示例数据、模型名与游戏美术用于说明布局。程序运行时使用项目数据、现有服务设置和可编辑的场景资源。[查看生成提示词](prompts.md)

| 设计图 | 实际渲染 | 操作 |
| --- | --- | --- |
| [启动器](concepts/01-launcher.png) | [标准窗口](screens/launcher-1280x800.png) · [窄窗口](screens/launcher-720x520.png) | 选 App、2D Game 或 3D Game，填写想法后创建 |
| [App](concepts/02-app.png) | [默认](screens/app-default.png) · [选中](screens/app-toolkit.png) · [小窗口](screens/app-layout-540.png) · [标签](screens/app-tag-menu.png) · [设置](screens/app-settings.png) | 普通单击执行业务。Alt+单击或右击选中按钮 |
| [2D 游戏](concepts/03-game-2d.png) | [默认](screens/2d-default.png) · [选中](screens/2d-toolkit.png) | 点精灵后可改位置、打开动作编辑器或请求 AI 修改 |
| [3D 场景](concepts/04-scene-3d.png) | [默认](screens/3d-default.png) · [选中](screens/3d-toolkit.png) · [变换](screens/3d-transform.png) · [关卡](screens/3d-level.png) | 点对象后可改变换、进入关卡工具或请求 AI 修改 |
| [属性与 AI](concepts/05-properties-ai.png) | [属性](screens/app-properties.png) · [AI](screens/app-ai.png) | 分别打开，AI 沿用已有的实例、集合及规则授权范围 |
| [命令和工作台](concepts/06-workbench.png) | [工作台](screens/workbench-1280.png) · [小窗口](screens/workbench-540.png) | F10、Ctrl+K 或右击空白打开命令。Tools 打开工作台后，再按 F10 可同时显示命令栏 |
| [项目、设置与导出](concepts/07-projects-settings-export.png) | [打开项目](screens/03-launcher-projects-modal.png) · [启动器设置](screens/02-launcher-settings-modal.png) · [编辑器设置](screens/05-studio-settings-modal.png) · [导出](screens/export.png) · [窄窗导出](screens/export-540.png) | 弹窗单独居中显示，关闭后可继续编辑原来的草稿 |
| [专业编辑器](concepts/08-studios.png) | [动画预览](screens/sprite-animation.png) | 在精灵工具中选 Animate，或从 Studios 进入专业编辑器 |

## 设计与实拍对照

| 场景 | 设计图 | 实拍 |
| --- | --- | --- |
| 启动器 | ![启动器设计](concepts/01-launcher.png) | ![启动器实拍](screens/launcher-1280x800.png) |
| App | ![App 设计](concepts/02-app.png) | ![App 工具条](screens/app-toolkit.png) |
| 2D 游戏 | ![2D 设计](concepts/03-game-2d.png) | ![2D 精灵工具条](screens/2d-toolkit.png) |
| 3D 场景 | ![3D 设计](concepts/04-scene-3d.png) | ![3D 物体工具条](screens/3d-toolkit.png) |
| 属性与 AI | ![属性与 AI 设计](concepts/05-properties-ai.png) | ![属性](screens/app-properties.png) ![AI](screens/app-ai.png) |
| 工作台 | ![工作台设计](concepts/06-workbench.png) | ![工作台](screens/workbench-1280.png) |
| 项目与导出 | ![弹窗设计](concepts/07-projects-settings-export.png) | ![设置](screens/02-launcher-settings-modal.png) ![导出](screens/export.png) |
| 动画编辑 | ![动画设计](concepts/08-studios.png) | ![动画编辑](screens/sprite-animation.png) |

## 独立运行

导出后从独立 Player 启动的 [App 中文任务](screens/03_cjk_path_focusflow_cold.png)、[2D 关卡](screens/03_player_torchkeep_midplay.png) 和 [3D 关卡](screens/03_cold_skybeacon_midrun.png) 保留各自的业务控件或游戏信息。编辑器工具不会随产品显示。

## 实现边界

- 启动器插画、图标与选中态由原生 Iced 控件和 Canvas 绘制。设计 PNG 只用于评审，不打包到运行程序。
- 默认 Stella 宿主采用石墨灰、淡紫色和分层浮窗。工程显式声明的 AutoUI 主题独立解析。新模板调整了默认内容，打开既有工程不会自动重写源码和资产。
- App 预览和 Player 共用控件样式。2D 模板的地砖、灯笼和角色使用各自的 PNG 资源。3D 模板仍以实际场景网格、相机和灯光渲染，选中框使用可拾取网格的投影包围盒。画面中不会固定显示品牌、编辑器网格或主工具栏。
- 3D 模板中的拱门、塔楼、石碑和远景岩层来自四个可替换的 GLB 文件。两座拱门共用网格，各自拥有独立的选取和变换。远景不参与拾取。[模型生成脚本](../../../crates/forge-app/assets/sky-ruins/build_models.py) 仅用于重建这些资源。
- Studio 和独立 Player 共用日间、黄昏、夜晚照明及游玩镜头参数。Play 使用 54° 垂直视场角的跟随镜头。退出后恢复编辑视角。右键拖动环绕，滚轮缩放。
- 设计图中并排的面板代表互斥状态。工作台显示项目本身的源文件，导出保留既有 AC 和 A2R 入口。小窗口会改变工具排列或启用滚动。
