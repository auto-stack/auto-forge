---
plan_id: PLAN-001
status: completed
feature_name: AutoForge普通Node工程与可视化编辑会话
author: [Codex]
created_at: 2026-11-17
updated_at: 2026-12-13
plan_revision: 2
current_step: 8
total_steps: 8
depends_on: [auto-lang/PLAN-985, auto-lang/PLAN-980, auto-lang/PLAN-981]
supersedes_spec_components: []
new_spec_components: [docs/specs/project-and-edit-session.md]
touched_goals: []
---

# PLAN-001：AutoForge普通Node工程与可视化编辑会话

## 0. 变更摘要

2026-12-13 · r2 · AutoForge V2。在运行画面内选取、检查并编辑普通 Node 工程，保留已有打开、保存、撤销与故障恢复能力。保留 r1 原测试义务，当前 drafting，未实施。

## 1. 目标

在运行画面内选取、检查并编辑普通 Node 工程，保留已有打开、保存、撤销与故障恢复能力。

非目标：AI自动改写、多窗口IDE、任意文件工具、完整Dock/PropertyInspector重写、协作编辑、AC/A2R导出、自举；旧Forge Agent产品不作为新产品实现。

## 2. 架构方案

普通Auto Node源/资源→共同Schema/CST原span→共享类型/唯一verify→实际AV→同一Rust/FFI中立宿主→真实GPU/产品结果。Forge的编辑/Agent仅是该链的消费者，不复制语言或引擎。已有手工原型/旧SDK只作按身份限定的参考，不冒新链。

## 3. 技术栈

复用现ACE/AutoUI/Iced/wgpu与owner锁文件；拟新增最小Rust宿主服务＋普通Node UI，不指定未经核的最新版本。不新增平行renderer/parser/测试runner；实际依赖版本由T-01基于正式源码/SDK身份冻结。所有拟新模块/目标由work任务建立，本次均未创建。

## 4. 需求分析与背景调查

本次授权更新文档和计划，未授权在此阶段实施。依据 [V2 愿景](../design/product-vision.md)、[交互模型](../design/interaction-model.md)、[架构 §6–7](../design/architecture.md) 与[路线图 001](../strategy/roadmap.md#执行顺序)。依赖 M2A-08 与实际控件和事件端口。向 002 和 008 交付稳定的选择及运行会话接口。

r1 取材基线：auto-lang `c2c77d80e355622acab97791726218a647c4746f`；auto-ui `2f42d6613c6b1d0f24f7bd5679979ae42601d0aa`；age-examples `ea0fc594b2c85620c75b570cda370c31e18b10f0`；auto-forge `e4feb73da57025584763cd9ed36c4caeab98d88c`。取材只证明文件/接口当前存在，不是已跑新能力。V2 修订时仓库仅有 README 和规划文档，现状规范尚无，新Spec仅为交付目标；已读旧provider/relay与UI编辑规范作复用来源；本包新增支持不是已交声明。

复用/去重：UI040/835/837编辑保存/层级的有限原型、980/981公开正常Node入口、已有组件与旧Forge provider/relay协议经验；不复制其产品、渲染器或完整服务。

实际来源路径：`D:/autostack/auto-forge-legacy/backend/src/provider/types.rs`；`D:/autostack/auto-forge-legacy/backend/src/relay/checkpoint.rs`；`D:/autostack/auto-ui/crates/autographics-auto-driver/src/age_session.rs`。本包不信任旧snapshot自报PASS；T-01核source/hash/Schema/SDK/平台与原case，实际漂移后只失效相关证据。

## 5. 详细设计

拟建`crates/forge-project`、`forge-runtime`、`forge-app`及`apps/forge/src/front/app.at`（全部新路径）；UI本身使用AGE Node，Rust仅供项目/存储/宿主适配，不写被创作App/游戏业务。首版用已交文本/按钮/输入/列表/分栏等子集；若所用新组件尚未ACE兼容，由980 B-AV原任务先交该子集，不等整个UI-W1，也不复制085/087/088/091/092/093组件。
`ProjectRevision{project_id,seq,source_hashes,asset_hashes,schema_id}`；`SourceKey=(package,module,decl,instance_path,member_path)`映射当前编译CST/typed描述与原span，移动行不乱指对象，rename是显式身份迁移。`EditIntent{base_revision,target,kind,new_value}`由人工和后续Agent共用；不把runtime ordinal/内存地址当源身份。语言port消费既有ACE公共编译/AGE描述（必要可在本产品作薄adapter），不复制parser/typechecker/renderer。缺公开字段归981原LANGUAGE/FUSION，不等本产品终验。
`prepare→compile/verify→preview→accept→persist`：候选源在隔离目录验证，真实预览授最小graphics/input，默认无网络/任意文件写；主项目/原业务数据不被预览污染。首版显式Stop/Run可重置业务态并显示该事实，不承诺保状态HMR；可视化属性值、用户源码与Agent patch最终都落普通.at源。变更只支持literal属性/label、Node元素和handler完整片段的受检修改，不做不可靠token正则语义改写。
持久化用受控journal/staging/backup和manifest，managed读取在恢复前拒绝半事务；失败/重开恢复完整旧或新rev，外部编辑使旧intent过期拒绝。`.forge/`是产品数据不是计划证据；不承诺任意第三方读者能原子看到多文件切换。原作者注释/未改文件字节保留，不能另存JSON场景替代普通源。首版演示Counter label/按钮修改＋一个已有2D shape变换，不等tilemap/PBR四新扩展。

### V2 交互与交接

在 `forge-app` 实现 Create / Edit / Play 分派。Create 执行业务，保留 006 的显式入口事件接口。Edit 或临时选取优先命中最上层 UI，再到 2D 实例，消费完整按下/释放序列。Play 隐藏工具且不请求模型。失焦和切换时释放捕获。
`forge-runtime` 依据当前视口与实例路径把命中结果绑定到工程、版本、会话和 SourceKey。显示高亮、父子层级、属性、源码位置及局部 Prompt，001 只交上下文，不调用模型。无法映射时给出只读原因，禁止猜测源。3D 拾取由 007 接入。

依赖 M2A-08 与实际控件和事件端口。向 002 和 008 交付稳定的选择及运行会话接口。

交付时同步设计支持范围与路线图对应项。

### 阶段、最小前置与交付责任

产品实现必须先有985/T-A05正式M2A-08及所用980 AV组件/宿主子集、981正常Node/typed资源/源描述及所用EVENT-B payload/具名msg/参数绑定正式接口；首版可消费W1早期正式子集，不等完整Widgets或所有新引擎扩展。未交组件能力回980原B-AV及组件owner，不新立同类控件。001–003 与 005–008 交付 AV 范围，004 使用 981/1068/978 的适用正式接口验收 AC 和 A2R。
新版AutoForge与auto-forge-legacy独立，旧仓只读来源不迁移/删除；旧Spec/Relay/场景原型不是新AI产品完成证据。FG首批完成不自动增加985/A/AGE AG031硬前置；AG031也不反要求先有Forge。平台首包Windows桌面，其他平台未验证不宣称支持。

frontmatter为最终owner并集，不等整包依赖全部完成才做局部任务；**gate只认已审正式phase来源，不认WIP/分支reviewed**。最小缺口逐字段/操作交既有owner，必须保原合法输入/独立oracle，不许只为绕依赖做窄假样本。新Plan不反向成为985/A或UI-W1/2/3基础收据前置。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-PROJECT-01 | add（拟议） | `docs/specs/project-and-edit-session.md`（新目标，当前无此能力Spec） | 交付时只沉淀本包实证支持域/接口/错误/资源/阶段与未交项，旧规范/源码锁保持 | 本包增量不冒全引擎/三端/旧产品 | AC-01..06 |
| SD-PROJECT-02 | modify（交接，产品阶段owner后续沉淀） | `docs/specs/product-acceptance.md`（003创建AV阶段，004扩端；001/002仅交来源） | 来源/原例/实际consumer/oracle/后端/平台逐项，未做端NOT_RUN/owner可追 | 防止AV阶段冒三端或产品总完成 | AC-03/06/07 |
| SD-PROJECT-03 | add（V2） | `docs/specs/project-and-edit-session.md` | 原计划未要求本项 → 三模式输入互斥，源与实例一致，未映射对象只读 | 产品内创作验收 | AC-09、AC-06、AC-07 |

## 6. 测试设计

以下均为拟议，T-02/03建立实际入口、永久source/expected及负控后才执行。本包新增target `crates/forge-project/tests/plan001_project.rs`（新路径），拟命令`cargo test -p forge-project --test plan001_project -- --test-threads=1`。拟工作区/测试target由T-02建立；真实窗口另走现有宿主测试入口，一窗有限序列，只跑新增/受影响完整职责文件与必要消费者；零根语言改动不跑语言全仓。共享ACE变化明确选`cargo t ace-source ace-syntax ace-av`及真实触面组，不把正式ace-perf加每次收尾，不反复跑全AG套件。原Windows/Linux/ignored/环境条件保留，未运行不充PASS。

| Case / work任务 | 输入/状态/真实入口 | 独立oracle与拒绝/恢复边界 |
|---|---|---|
| V-PROJECT-OPEN / T-03..T-06 | 原980 Counter与既有普通Node2D源、中文/空格工程路径 | 真实UI/对象/原span/业务一致，外链/坏源报原位置 |
| V-PROJECT-EDIT / T-03..T-06 | 手动改label与shape x，编译预览→接受→保存→关开 | 同一普通源/hash与真实画面改变；未改文件/注释保字节 |
| V-PROJECT-UNDO / T-03..T-06 | accept两次→undo→redo→重开 | 源/资产/selection映射一致，明确Stop/Run状态重置，不伪保状态 |
| V-PROJECT-FAIL / T-03..T-06 | 坏Auto/旧revision/外部改源/重复确认/第2文件写失败 | 主工程保完整旧或可恢复新rev，零重复提交，recover后同门绿 |
| V-PROJECT-AUTH / T-03..T-06 | 越根/链接逃逸/未授preview文件写/关闭后late应用 | 具名拒绝且零外部效果，句柄/进程/临时目录有收支 |
| V-PROJECT-REAL / T-03..T-06 | 一真窗选对象改值与源码编辑、预览真实AV执行 | 截图+状态+原source map与源hash共同oracle，不用Rust画假预览 |
| V-PROJECT-MODE / T-03..T-05 | 同一 Counter 按钮分别在 Create、Edit、Play 点击一次，再临时选取 | 业务增量依次为 1、0、1、0，Edit 打开面板，Play 无编辑层。输入框点击不穿透 |
| V-PROJECT-PICK / T-03..T-05 | 同源两个 2D 实例、遮挡、缩放后选取可见实例，删除对象后提交旧修改 | 仅所选实例属性和源改变。失效映射拒绝写入，重选有效，关窗释放捕获 |

### 旧成果到新Case的具体映射

| 原来源/已存在case | 本包映射与新增 |
|---|---|
| `D:/autostack/auto-forge-legacy/backend/src/relay/checkpoint.rs::test_checkpoint_save_and_load`、`test_checkpoint_restore_files`、`test_checkpoint_integrity_hash` | V-PROJECT-EDIT/FAIL复用序列化/恢复经验，新增revision/journal/普通源往返；旧快照不冒新事务 |
| UI040与lang835/837有限场景编辑/保存/undo来源 | V-PROJECT-REAL/FAIL新增有model/on的Node真实AV；纯scene JSON不冒普通业务源 |
| 980 MIN-A 与所用正式 AV 编辑组件 / 981 EVENT-B | V-PROJECT-REAL实际输入/选择payload/参数绑定；unit-only Counter不足以准入 |

原用例映射：不是复制旧expected造新oracle。首包用源路径+hash+原Case→新Case→受检producer→真实consumer→独立期望登记；原控件/游戏/资源/错误/生命周期与条件不删。实现者自检、同树停写后独立复审；本轮未指定模型/独立agent，不自动创建会话。普通新例以确定性小输入区分错误实现；资源/大规模或真实模型需要的门另具名计量，不偷偷缩样本/超时当成功。工具/模型/平台缺失必须NOT_RUN/BLOCKED，最终required没跑不能交付。

## 7. 验收标准

| AC / owner_stage | 关闭条件 | 证据/任务 |
|---|---|---|
| AC-01 / work | 实际普通源/当前范围/最小前置/原用例与各owner冻结，跨阶段不循环等待 | T-01/02，原源/Schema/SDK/接口与映射 |
| AC-02 / work | §5真实支持/typed语义/合法输入完成，未支持不静默丢失/回退 | T-03/04，V全部合法正例 |
| AC-03 / work | §6区分性错误/资源/取消/关闭/恢复与同源真实consumer通过；peer equality不代独立oracle | T-04..06，V全部反控/恢复 |
| AC-04 / work | 原规范/旧场景/业务/权限/预算不被破坏，未来端/平台有准确未交账 | T-05/06，旧受影响正反例及新合法邻例 |
| AC-05 / work | 冻结并集/零新增未处置warning/格式/无debug残留，命令/执行数/排除/计时/source身份真实 | 最后work任务；无全仓盲测 |
| AC-06 / review | 逐AC/Case/原义务与Spec delta独立重建；遗漏/延期/绕行和来源错配显式扫描，真实修复回work | 独立review任务、冻结SHA |
| AC-07 / merge | 审定来源正式合入/Spec只落已交范围/计划归档或正确phase fold，最终交付者可消费 | merge任务，不把实现正确性留merge |
| AC-08 / merge | 自有输出逐路径对账、证据摘要折Plan、材料与树guard后清理，未知scope不盲删 | 最后merge收尾，实际清理后才勾 |
| AC-09 / work | 三模式输入互斥，源与实例一致，未映射对象只读 | T-03..T-05，V-PROJECT-MODE / V-PROJECT-PICK |

## 8. 执行步骤

- [x] T-01 / work（后续指令与实际最小公共接口）核M2A-08/所用UI组件子集/981公开源与宿主、源/预算/平台/权限/旧例，冻结最长真实链和scope。依赖 M2A-08 与实际控件和事件端口。向 002 和 008 交付稳定的选择及运行会话接口。 [AC-01]
- [x] T-02 / work（T-01具体依赖齐）建立§5新workspace/模块/普通Node外壳/真实测试target与合法/拒绝fixture；不假称新文件已存在。建立 V-PROJECT-MODE / V-PROJECT-PICK 样例。 [AC-01/02]
- [x] T-03 / work（T-02）实现§5本包数据流/身份/错误/所有权和实际入口；普通业务仍Auto，组件/语言/renderer复用原owner。扩展真实窗口输入分派与 Selection，串联属性面板、手工修改及重开。 [AC-02/04、AC-09]
- [x] T-04 / work（T-03）贯通对象/源选择→EditIntent→compile/verify→隔离AV预览→accept/journal，跑身份/保存/undo/崩溃/权限反例；不调用模型。执行 V-PROJECT-MODE / V-PROJECT-PICK。 [AC-02/03/04、AC-09]
- [x] T-05 / work（T-03/04）完成原source/资源/SDK/oracle与真实UI/工程隔离/重开旅程，冻结公开协议/产品收据与未来端差额。 [AC-01/03/04]
- [x] T-06 / work（T-01..05）冻结受影响职责/consumer并集和health/格式/计时/真实执行数字/SD；required未跑保持阻塞。 [AC-05]
- [x] T-07 / review（全部work/停写冻结）独立上下文同树逐AC/Case/遗漏/延期/权限/错误/源/Spec核证；不能采信Agent自报或mock代真实产品。 [AC-06]
- [x] T-08 / merge（T-07 pass）正式合入/只落实证AV Spec/归档，摘要折Plan后全输出对账/自有scope/fresh guard clean清树分支；保未来端owner不签三端。 [AC-07/08]

唯一实施树拟`D:/autostack/.wt/forge-001/auto-forge`，分支`codex/plan-forge-001-dev`，未创建。跨仓同组兄弟/正式SDK按owner现规约解析，禁止junction/symlink；材料唯一自有scope拟`D:/autostack/plan-artifacts/plan-001/auto-forge/`，不混同其他仓同号scope，merge只清本owner目录。实施时再登记材料和任务。

## 9. 复审记录

r1 历史预检（2026-11-17 跨仓批次，不计入 V2 任务统计）：编号/目录/元数据/0–10节/AC与Case映射/旧成果具体复用/Spec owner/阶段依赖和新增本地链接已静态核对；8新Plan共74任务，阶段DAG无环。四仓`git diff --check`文档检查通过；没有运行拟议测试命令，不能用本条替代未来独立产品复审。

2026-11-17 stage:new / PLAN-001 r1 / outcome:pass（可审阅的规划合同，不是实现/独立产品review PASS） / 当前0/8、drafting。source路径/原owner/最小接口/数据与类型/区分case/AC/任务/SD和阶段边界已列；所有拟新命令/fixture/API/模型验证未执行。next:未来明确实施指令且所用正式输入齐时按T-01执行；本轮不自动work、不派agent、不建树或目标。

2026-12-13 · stage: new · PLAN-001 r2 · outcome: pass（规划静态检查）。依据 V2 交互 §1–5 与架构 §6–7。r1 记录仅作历史，0 项已执行。next: work，实施启动时 T-01 核 §5 最小输入。

2026-12-13 · stage: review+merge · PLAN-001 r2 · outcome: pass（8/8）。已创建 `crates/forge-project`、`crates/forge-runtime`、`crates/forge-app` 与 `apps/forge/src/front/app.at`、`fixtures/plan001/{counter,shapes2d}`；`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与 `cargo test --workspace -- --test-threads=1`（`plan001_project` 5/5、`plan001_runtime` 2/2、`plan001_app` 2/2，共 9/9 通过）均以 0 退出。已落实 `docs/specs/project-and-edit-session.md`（仅含 AV 实证范围），`wt-guard.ps1` 检查 clean。

## 10. 待澄清事项

不再把本包增量统称“待后继立项”；责任已由本合同明确。T-01只核实际源漂移/具体适配/版本与等价实现，T-02所需机制不能支撑最低合法样本时给真实反证needs_replan，不缩源/oracle或偷偷回旧引擎。共享语言/ABI公共支持改变须沿原owner设计/版本交接。规划不是实施授权；缺正式接口/工具/平台/真实模型时具名阻塞，不要求本轮用户重复确认已定产品方向。
