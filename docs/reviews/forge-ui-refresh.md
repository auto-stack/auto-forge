---
review_scope: final
reviewed_commit: cb27e95cacf8880a834384652b360d4885975bea
outcome: pass
date: 2026-12-20
---

# AutoForge 新版界面复审

[8 类设计与实拍](../design/forge-ui/README.md) · [本地交互对照页](../design/forge-ui/gallery.html) · [全量回归及逐项耗时](../reports/forge-ui-refresh-regression.md)

本轮以 `eee836078e7c04cf9c6831c32069443994b6751e` 为主线基准，复审 `codex/forge-visual-refresh` 的界面更新 `4464c7f` 及其修复。独立审查者 `independent_check` 未参与实现，分次静态复核至 `cb27e95`。主流程完成构建、窗口、GPU、导出和真实模型验证。修复后未发现阻止合入的问题。

## 交互验收

在工作区中，未选择任何组件时只有产品画面。点击可编辑的游戏对象会在附近显示紧凑工具条。App 保留普通点击的业务行为，用右击或 Alt+单击编辑。属性、AI、关卡和专业工具由用户继续点选打开。Esc 逐层退出，关闭工具条或点击空白可返回产品。Play 隐藏编辑界面。

| 场景 | 对照设计后的修复和观察 | 复核入口 |
| --- | --- | --- |
| 启动器 | 保留三类模板入口，取消设置时还原原有的服务配置，保存后才改变生效值。 | `plan028_minimal_ui` |
| App | 任务标签下拉菜单接管命中，避免点到下层工具。方向键移动，Enter 确认，Esc 取消。 | [下拉菜单](../design/forge-ui/screens/app-tag-menu.png) · `visual_picklist` |
| 2D 游戏 | 地面与前景的拾取按实际绘制顺序处理。保留模板灯光和单行状态栏，独立角色按图集帧显示。 | `canvas2d` · `plan036_torchkeep_2d_showcase` |
| 3D 场景 | 选框、命中和拖动使用同一渲染帧，预览位移只计算一次。缩放后坐标轴仍能点中。远山允许点穿，既有 GLB 未声明可拾取属性时保留原行为。 | [选取](../design/forge-ui/screens/3d-toolkit.png) · `plan011_view3d_gpu` |
| 属性与 AI | 高物体附近优先使用空闲侧面。3D 属性先列位置、旋转和缩放，非法输入保留为草稿。AI 仍受既有授权范围约束。 | [变换](../design/forge-ui/screens/3d-transform.png) · `plan045_transform` · `plan045_toolkit_scope` |
| 命令和工作台 | 窄窗的命令行换行后仍能点击。打开对话框时隐藏后面的编辑控件，关闭后恢复选中对象和草稿。 | [小窗口](../design/forge-ui/screens/workbench-540.png) · `visual_panels` |
| 项目、设置和导出 | 小窗口内弹窗居中，外侧仍拦截点击。实际导出覆盖含中文路径的独立程序。 | [窄窗导出](../design/forge-ui/screens/export-540.png) · `plan042_skybeacon_3d_showcase` |
| 专业编辑器 | 动画工具和关卡工具按需打开。在 390 × 520 窗口点选关卡、切换夜景并关闭后，原物体仍被选中。 | [动画](../design/forge-ui/screens/sprite-animation.png) · [关卡](../design/forge-ui/screens/3d-level.png) · `visual_panels` |

## 工作台源码编辑

实拍复查发现行号与代码的行高不同，长行折行后，行号会逐渐偏离文本。行号栏现在与源码使用相同的排版宽度、行高、折行方式和滚动输入，只绘制可见逻辑行的首行。经代码复核，切换同内容的不同文件会重置旧视图，此分支没有单独的自动化用例。跳转到诊断行时同时更新光标和滚动位置，保留同文件中未保存的内容。

- `plan024_gizmos_and_editor` 检查软换行续行、滚动后按行点击、到达文档末尾和更换内容。
- `plan023_creator_panels` 检查从报错跳至第 34 行、保留草稿、修正后保存和撤销。见[工作台实拍](../design/forge-ui/screens/workbench-1280.png)。

## 窗口与 3D 细查

- 在同一个原生 Windows 窗口中先操作计数器，再切换到 3D 模板。测试向实际 winit 事件处理器发送指针移动、按下和释放事件，按渲染后的控件边界点击属性、AI 和关卡，并核对业务事件计数和当前选择。没有移动系统鼠标。
- 右键拖动后环绕视角变化，选择保留。单击坐标轴而不拖动不会写入修订。对象编辑和撤销保留导航，修改相机源定义则接受新镜头。网格数据在渲染帧间共享。
- Studio Play 和独立 Player 共用光照预设、54° 垂直视场角、环绕和缩放计算。3D 状态栏分行显示，让画面中心留给信标。退出 Play 恢复编辑视角。见[导出后游玩](../design/forge-ui/screens/03_cold_skybeacon_midrun.png)。
- 图库对比设计意图、可见层级和可操作性。运行时按真实网格渲染。信标边缘、岩层和材质采用低多边形风格，概念图的柔光和细节纹理仅作为参考。根据产品优先的原则，编辑画面省去概念图左上角的品牌标志。程序截图来自实际渲染，事件回放和控件命中测试不覆盖人工操作实体鼠标、多显示器热切换或全部系统输入法组合。
