# 新版AutoForge产品与架构设计

2026-12-13 · V2 架构基线。第一波（001–008）已交付工作区五个核心库（`forge-project`、`forge-runtime`、`forge-agent`、`forge-app`、`forge-outputs`）与 `apps/forge/src/front/app.at`（49/49 集成测试通过）；第二波继续交付独立桌面端与 GPU 视口。见[愿景](product-vision.md)、[交互](interaction-model.md)、[AGE 三路线](../../../auto-lang/docs/design/strategy/age-m2-three-route-strategy.md)。沿用普通源、真实预览、人工接受与输出边界。

## 1. 从运行产品进入编辑

打开已有工程或选择 App / 2D 游戏 / 3D 游戏并输入 Prompt。005 生成首个可操作 App 或游戏首页，006 引导补全尚未定义的交互。003 验证 App 和 2D 实际创作，007 验证 3D 场景。Counter/AddTwo 和 UI058/AG023 保留为独立回归。用户在真实产品内选中对象，经属性或语言修改，试用后决定是否接受。

## 2. 产品布局与组件复用

真实 AGE 画面占据主视图。创作层负责 Create / Edit / Play 事件分派、就近属性和语言输入，工程树、源码、差异与诊断按需展开。创作层不进入被创作产品的源闭包。首版用已交Label/Button/Input/List/现布局子集，不强依完整专业Dock/PropertyInspector；085/087/088/091/092/093可用时消费，不复制组件。Node UI拟`apps/forge/src/front/app.at`，Rust仅承载项目/存储/模型/宿主服务，产物App/Game玩法仍Auto。

UI真实输入会用到EVENT-PAYLOAD/PARAMS-B及980所需AV输入/列表子集，故仅有M2A-08不是这些字段已交的证明。Forge001 T-01列最小字段/端口并消费980 B-AV早期正式子集与981 EVENT-B，不等整个UI-W1；产品终验不反置为这些producer的完成门。

## 3. 模块与公共协议

| 模块 | 核心事实/协议 | owner边界 |
|---|---|---|
| `forge-project` | `ProjectRevision,SourceKey,AssetRef,Changeset,EditIntent,Journal` | 普通源是authoritative；CST/场景/属性为当前rev派生，操作只写授权工程 |
| `forge-runtime` | `LanguagePort,PreviewRequest,Observation,RuntimeSession` | 消费真实ACE/AGE公共接口；若source/Schema字段未暴露由981现LANGUAGE/FUSION补最小port，不造parser/renderer |
| `forge-agent` | `AgentPort,ContextSnapshot,Proposal,JobState,ToolResult` | 只产不可信提案与请求，不能凭模型文本扩大权限/直接写根 |
| `forge-app` + Node UI | 用户选择/差异/预览/接受/失败恢复 | 通用控件复用，显示真实任务状态，取消请求不假装已取消 |
| `forge-outputs` | `OutputRequest,OutputReceipt` | 978/981/1068构建/ABI/包型的consumer，AC/A2R按三波分别验 |

数据草图：`ProjectRevision{project_id,seq,files[(relpath,sha)],assets[(relpath,sha)],schema_id}`；`SourceKey{package,module,decl,instance_path,member_path}`；`EditIntent{base_revision,target,kind,new_value}`；`Proposal{job_id,base_revision,context_hash,edits,assets,explanation}`。key是逻辑符号/路径不是运行ordinal；span只在其source revision有效。外部编辑/rename必须重绑定，不以旧偏移误写；同工程/不同工程并发分别按revision与project_id隔离。

## 4. 修改、预览、持久化状态机

`prepare`核身份/授权/预算→共同compile/verify→隔离真实AV preview→显示diff/实际观察→用户accept→journal发布→保存/undo/重开。手动字面量/handler片段和Agent生成的源片段都由共同前门判语义。禁止第二JSON业务真相、token正则冒重命名和Rust画假预览。

源目录/资产根授权显式；路径归一后拒绝越根/链接逃逸。预览默认没有net/任意file写grant，项目内容传模型需产品明确授权。产品`.forge/`包含job/journal/staging/backup/manifest，不是计划证据目录。多文件发布只对managed reader给接受一致性：有未恢复journal时拒加载/先恢复；失败准确报告残留，下一次read是完整旧或新rev。不承诺普通OS任意第三方读者全局原子看到多个文件。

源/资产变更记录可undo/redo，但不暗回滚用户业务数据。已Applied后的晚cancel不得复活旧源；新job旧context/late结果零发布。close需回收preview/进程/临时文件/资源，外部pin按实际owner最后释放；只清计数不足以证明释放。

## 5. Agent执行与可观察性

复用旧provider/types和relay/checkpoint/handoff/budget经验，避免导入旧Vue、知识账本/通用多Agent平台。一个实际可用provider的stream/拒绝/错误/重试由Forge002负责；测试provider只补确定性控制，不能代真实模型交付。context只含授权工程/只读依赖白名单，禁止发送API key/未授外部文件。

首包提案policy max16文件/256KiB补丁；是可版本化产品任务界限，不是Auto语言上限。job=`Queued→Planning→Proposed→Validating→PreviewReady→Applied`或Rejected/Cancelled/Failed；工具/编译/运行有真实开始/结束/输出/错误身份和资源预算。cancel必须等实际任务停妥/late失效，provider不配或模型不可达要NOT_RUN/BLOCKED，不以动画或模型自报签成功。

必要测试：真实provider完成AddTwo并实际6→0；受控模型给坏源再修复；外部人工改源让旧proposal失效；越根/超预算/权限拒/重复接受/cancel各阶段/发布第2文件故障；每个拒后同门合法恢复。真实模型不强求相同自然语言，仅校验编译/源/业务和产品状态oracle。

## 6. 创作会话与职责

| 生产方 → 消费方 | 拟议数据与约束 |
|---|---|
| 001 运行宿主 → 属性面板 / 002 | `Selection(project_id, revision, session, frame, SourceKey, instance_path)`。按视口、层级与命中结果解析源。选中时固定身份，提交时重验，帧序号只用于判断拾取是否有效 |
| 002 上下文 → 提案 | `ContextSnapshot` 仅含获准的工程片段、请求范围、现有对象和诊断。区分局部、全局、集合及规则。输出统一 Changeset，含新增源和资源声明，权限与预算沿用 §5 |
| 005 新建页 → 001 项目服务 | `CreationRequest(kind, prompt, request_id, destination)`。分配隔离的空基线，模板只读，选择已有非空目标时拒绝覆盖。验证后首次接受才发布到新工程 |
| 006 入口 → 002 / 001 | `CreationSlot(owner_key, action, target_kind)` 来自普通源中的显式声明，业务目标绑定也在源中。创作层解释待补全事件。对话状态属于会话，产品运行不需要 Agent |
| 006 项目记忆 → 002 | `.forge/` 仅保存用户确认的偏好、来源版本与引用，按工程隔离，可查看、纠正、删除。撤销或外部修改使不适用记录失效，重开从源重新判断完成度 |
| 007 3D 视口 → 001 | 从当前相机和视口拾取可见实例，通过当前映射定位到源。遮挡、相同模型多实例和失效映射分别验证。复用 AGE 拾取与渲染能力 |
| 008 运行会话 → 新预览 | 以稳定身份、状态类型、版本与资源代次判断兼容性。候选失败保留旧会话，旧资源等最后一个使用者释放。重置必须说明影响 |

### 入口状态与失败处理

未绑定 → 澄清或推荐 → 提案 → 隔离运行 → 接受并绑定。若已有足够上下文可直接提案。每个工程版本和入口同时最多一个在途请求。取消、拒绝、验证失败回到原状态，跨版本返回的结果作废。已绑定走业务事件，撤销后由当前源码重新解析。不能从无响应推断功能未实现。引导只在 Create 模式启用。

首版可显式 Stop/Run 重置。008 先支持兼容的属性和资源更新，遇到结构不兼容时允许放弃或明确重启。保留运行状态与撤销工程源码分别定义，不回滚外部用户数据。

## 7. 分阶段验收

执行顺序和依赖以[路线图](../strategy/roadmap.md)为准。003 形成 `FORGE-AV-CREATOR/1`（App、2D），004 先交 `FORGE-AC-OUTPUT/1` 再交 `FORGE-OUTPUTS-3/1`，其中 3 指 AV、AC、A2R 三后端。007 的 3D AV 验证独立记录，后续 3D 原生输出须另验。008 单列可保状态的变更类型。

真实模型、真实窗口输入、普通源码、独立业务结果、资产许可、保存重开和失败恢复都要有对应证据。004 从同源已接受版本导出，检查待创作入口与创作依赖泄漏，在没有 Forge 和模型配置的环境验证。复用 M2A-08、UI 波次与 AGE 实际所需正式接口，不反向阻塞 985/A 或 AG031。旧 auto-forge-legacy 只读保全。

### 第一波落地与第二波实证边界

- **第一波已实证（Windows x86_64）**：五个核心 crate 独立单测/集成测试全绿（`49/49`），涵盖普通源码校验、真模型 HTTPS SSE 提案、App/2D 创作与 `topdown-2d`、冷环境 AC/A2R 原生 DLL 输出与三端收据、`agp::render3d::raycast` 3D 拾取、兼容热更新原生播种与后台代次释放。
- **第一波明确留给第二波的缺口**：尚无 `auto-forge.exe` 桌面可执行入口；`LiveEditSession`、`World3dSession` 与 `forge-outputs` 尚未合流接入 `ForgeAppSession` 统一主会话；2D/3D 观测目前运行在软件栅格化/射线探测层，尚未驱动真实 `winit` + `wgpu` + `IcedSurface` + `view-3d` GPU 视口合成；AC/A2R 目前交付冷目录原生 DLL 运行器而非双机/双击独立 `.exe` 安装产物；3D 原生（AC/A2R）输出与跨平台导出仍为 `NOT_RUN`。
