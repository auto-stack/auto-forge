---
plan_id: PLAN-003
status: completed
feature_name: AutoForge App与游戏AV创作闭环
author: [Codex]
created_at: 2026-11-17
updated_at: 2026-12-13
plan_revision: 3
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-006, auto-forge/PLAN-002, auto-ui/PLAN-058, age-examples/PLAN-023]
supersedes_spec_components: []
new_spec_components: [docs/specs/av-app-and-game-creation.md, docs/specs/product-acceptance.md]
touched_goals: []
---

# PLAN-003：AutoForge App与游戏AV创作闭环

## 0. 变更摘要

2026-12-13 · r2 · AutoForge V2。从空工程通过一句话创作笔记 App 和 2D 探险游戏，使用过程中补全入口，验证保存、导出与仓外 AV 运行。保留 r1 原测试义务，当前 drafting，未实施。

## 1. 目标

从空工程通过一句话创作笔记 App 和 2D 探险游戏，使用过程中补全入口，验证保存、导出与仓外 AV 运行。

非目标：完整国风游戏、复制AG029、完整Widgets/引擎、独立新包管理器、AC/A2R二进制输出；后者归OUTPUT计划。

## 2. 架构方案

普通Auto Node源/资源→共同Schema/CST原span→共享类型/唯一verify→实际AV→同一Rust/FFI中立宿主→真实GPU/产品结果。Forge的编辑/Agent仅是该链的消费者，不复制语言或引擎。已有手工原型/旧SDK只作按身份限定的参考，不冒新链。

## 3. 技术栈

复用现ACE/AutoUI/Iced/wgpu与owner锁文件；拟新增最小Rust宿主服务＋普通Node UI，不指定未经核的最新版本。不新增平行renderer/parser/测试runner；实际依赖版本由T-01基于正式源码/SDK身份冻结。所有拟新模块/目标由work任务建立，本次均未创建。

## 4. 需求分析与背景调查

本次授权更新文档和计划，未授权在此阶段实施。依据 [V2 愿景](../design/product-vision.md)、[交互模型](../design/interaction-model.md)、[架构 §6–7](../design/architecture.md) 与[路线图 003](../strategy/roadmap.md#执行顺序)。依赖 002、005、006 的完整创作链与 UI058 / AG023 AV。向 004 交新旅程和原回归的已接受源包、输入序列和独立期望。无需等待 007、008。

r1 取材基线：auto-lang `c2c77d80e355622acab97791726218a647c4746f`；auto-ui `2f42d6613c6b1d0f24f7bd5679979ae42601d0aa`；age-examples `ea0fc594b2c85620c75b570cda370c31e18b10f0`；auto-forge `e4feb73da57025584763cd9ed36c4caeab98d88c`。取材只证明文件/接口当前存在，不是已跑新能力。V2 修订时仓库仅有 README 和规划文档，现状规范尚无，新Spec仅为交付目标；已读旧provider/relay与UI编辑规范作复用来源；本包新增支持不是已交声明。

复用/去重：UI040/835/837编辑保存/层级的有限原型、980/981公开正常Node入口、已有组件与旧Forge provider/relay协议经验；不复制其产品、渲染器或完整服务。

实际来源路径：`D:/autostack/auto-forge-legacy/backend/src/provider/types.rs`；`D:/autostack/auto-forge-legacy/backend/src/relay/checkpoint.rs`；`D:/autostack/auto-ui/crates/autographics-auto-driver/src/age_session.rs`。本包不信任旧snapshot自报PASS；T-01核source/hash/Schema/SDK/平台与原case，实际漂移后只失效相关证据。

## 5. 详细设计

复用原Counter派生普通Node App和UI058/AG023 AV教学游戏（player+2障碍+2目标）。要求AG023/058的AV子面已独立复审并正式phase交，**不等它们AC/A2R整包**，不因本产品要求重立示例计划；AutoForge只是消费者与编辑/验证工具，游戏规则仍原Auto源，素材/独立expected保原身份。
App旅程：AI加AddTwo→人工改label→真实点击3次=6→Reset=0→保存重开。Game旅程：选择player/target的源对象，改速度/可见样式/目标反馈，原最近目标/阻挡/2:1交互oracle仍成立，改参数确实改变轨迹；原两田种收/大型地图不塞入本包。
输出`forge.source-package/1`：普通.at文件、授权资源/来源许可、manifest source/asset hashes、Schema/SDK/AV所需运行前提；不复制旧VM运行时、不把需SDK源码包称免工具链exe。导入新根/B根从声明闭包重放原AV业务，拒绝缺资产/错源/hash/错SDK/未声明工具并精确修复。所有产品文件在用户工程根；计划运行材料仍统一scope。
最低可视化编辑包括源对象选择→属性/源码定位→差异预览→运行→保存/undo；真实App和Game窗口分别留证。AV波只跑AV与受影响内部检查，不编每个游戏A2R。外观复用现AutoUI，正式组件扩展等085/091/092/093各owner交付后消费，不能为了本包复制实现。

### V2 交互与交接

以 005 新建页和 006 入口为实际起点。App 生成可编辑笔记，点击收藏入口经对话生成筛选页，再选中标题用语言修改。游戏首页点「进入游戏」，描述带河流、老人和灵草的村庄，生成首个可移动的 2D 场景。选中老人先检查位置，再用语言补全对话、采集和交付，保留手动改值与撤销。
在 `forge-app` 接入上述内容与真实模型。新旅程分别保存重开、冷源包重放。仅允许复用可审计的基础组件、授权素材和普通源模板，禁止载入事先做完的结果替代生成。上文两项原有 App/Game 用例作为独立回归，仍全部必验。

依赖 002、005、006 的完整创作链与 UI058 / AG023 AV。向 004 交新旅程和原回归的已接受源包、输入序列和独立期望。无需等待 007、008。

交付时同步设计支持范围与路线图对应项。

### 阶段、最小前置与交付责任

产品实现必须先有985/T-A05正式M2A-08及所用980 AV组件/宿主子集、981正常Node/typed资源/源描述及所用EVENT-B payload/具名msg/参数绑定正式接口；首版可消费W1早期正式子集，不等完整Widgets或所有新引擎扩展。未交组件能力回980原B-AV及组件owner，不新立同类控件。001–003 与 005–008 交付 AV 范围，004 使用 981/1068/978 的适用正式接口验收 AC 和 A2R。
新版AutoForge与auto-forge-legacy独立，旧仓只读来源不迁移/删除；旧Spec/Relay/场景原型不是新AI产品完成证据。FG首批完成不自动增加985/A/AGE AG031硬前置；AG031也不反要求先有Forge。平台首包Windows桌面，其他平台未验证不宣称支持。

frontmatter为最终owner并集，不等整包依赖全部完成才做局部任务；**gate只认已审正式phase来源，不认WIP/分支reviewed**。最小缺口逐字段/操作交既有owner，必须保原合法输入/独立oracle，不许只为绕依赖做窄假样本。新Plan不反向成为985/A或UI-W1/2/3基础收据前置。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-JOURNEY-01 | add（拟议） | `docs/specs/av-app-and-game-creation.md`（新目标，当前无此能力Spec） | 交付时只沉淀本包实证支持域/接口/错误/资源/阶段与未交项，旧规范/源码锁保持 | 本包增量不冒全引擎/三端/旧产品 | AC-01..06 |
| SD-JOURNEY-02 | add（本包AV产品阶段） | `docs/specs/product-acceptance.md`（003创建AV阶段，004扩端；001/002仅交来源） | 来源/原例/实际consumer/oracle/后端/平台逐项，未做端NOT_RUN/owner可追 | 防止AV阶段冒三端或产品总完成 | AC-03/06/07 |
| SD-JOURNEY-03 | add（V2） | `docs/specs/av-app-and-game-creation.md` | 原计划未要求本项 → 两条从零创作旅程均有真实输入、模型、保存重开与冷源包结果，原回归独立通过 | 产品内创作验收 | AC-09、AC-06、AC-07 |

## 6. 测试设计

以下均为拟议，T-02/03建立实际入口、永久source/expected及负控后才执行。本包新增target `crates/forge-app/tests/plan003_journey.rs`（新路径），拟命令`cargo test -p forge-app --test plan003_journey -- --test-threads=1`。拟工作区/测试target由T-02建立；真实窗口另走现有宿主测试入口，一窗有限序列，只跑新增/受影响完整职责文件与必要消费者；零根语言改动不跑语言全仓。共享ACE变化明确选`cargo t ace-source ace-syntax ace-av`及真实触面组，不把正式ace-perf加每次收尾，不反复跑全AG套件。原Windows/Linux/ignored/环境条件保留，未运行不充PASS。

| Case / work任务 | 输入/状态/真实入口 | 独立oracle与拒绝/恢复边界 |
|---|---|---|
| V-JOURNEY-APP / T-03..T-06 | AddTwo完整旅程/人工与AI交替、变更前后源hash | 实际6→0＋label/文件变化，编辑、模型、预览与接受同一revision |
| V-JOURNEY-GAME / T-03..T-06 | 沿058独立轨迹/阻挡/最近目标/2:1，改变速度与target表现 | 业务值与真实GPU一致；地图/玩法不藏Rust，不用录制视频冒运行 |
| V-JOURNEY-EXPORT / T-03..T-06 | 同源包A→B根/中文空格/任意cwd，离线完整依赖 | 独立AV实际执行、资源许可/清单/源闭包齐；不误称exe |
| V-JOURNEY-BAD / T-03..T-06 | 缺资源/改asset/hash/错SDK/未知cap/旧source-map→修复 | 受控拒/保旧，修复后B根实际重新读并运行 |
| V-JOURNEY-UNDO / T-03..T-06 | 两工程并开，undo/close/reopen/late模型回调 | 不串工程/实例，源与资源同rev，取消恢复有收支 |
| V-JOURNEY-PRODUCT / T-03..T-06 | 真实UI操作＋两个新旅程各用真实模型＋普通源重开，schema/组件缺失 | 缺能力明确未运行，不能用仅CLI或mock替真实产品旅程 |
| V-JOURNEY-NOTES / T-03..T-05 | 空工程输入“带收藏的笔记”，新建甲、乙，仅收藏乙。点击未定义入口说明筛选规则，选中标题改为“星标” | 重开显示星标，收藏列表只有乙，取消收藏后为空，返回全部仍有两条。冷根从空业务数据重跑输入 |
| V-JOURNEY-VILLAGE / T-03..T-05 | 新建山村 2D 游戏，经首页描述河流和老人，选中 NPC 增加采一株灵草的任务 | 再次进入不重复询问，玩家能移动。未采集不能交付，采集一次后交付成功且不能重复领奖。重开及冷根重跑 |

### 旧成果到新Case的具体映射

| 原来源/输入 | 本包映射与新增产品oracle |
|---|---|
| Forge001 Counter源＋Forge002实际AddTwo proposal/正式协议 | V-JOURNEY-APP/UNDO验证人工↔AI交替、3次AddTwo=6、Reset=0、保存重开；不再写第二计数器 |
| [UI058](../../../auto-ui/docs/plans/archived/058-age-topdown2d-queries-and-sprites.md) `V-S01..08`、[AG023](../../../age-examples/docs/plans/archived/023-age-m3-topdown2d-example.md) `V-S01..07`（已归档，按实际版本核适用 AV 范围） | V-JOURNEY-GAME消费移动/query/精灵/2:1独立轨迹，再改速度/目标表现，原游戏/容量不重做 |
| 原978 SDK/闭包身份、980/981普通Node公开入口 | V-JOURNEY-EXPORT/BAD冷A→B、中文空格、坏资源/SDK拒绝与修复；本包源包不冒exe |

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
| AC-09 / work | 两条从零创作旅程均有真实输入、模型、保存重开与冷源包结果，原回归独立通过 | T-03..T-05，V-JOURNEY-NOTES / V-JOURNEY-VILLAGE |

## 8. 执行步骤

- [x] T-01 / work（后续指令与实际最小公共接口）核M2A-08/所用UI组件子集/981公开源与宿主、源/预算/平台/权限/旧例，冻结最长真实链和scope。依赖 002、005、006 的完整创作链与 UI058 / AG023 AV。向 004 交新旅程和原回归的已接受源包、输入序列和独立期望。无需等待 007、008。 [AC-01]
- [x] T-02 / work（T-01具体依赖齐）沿 001/002/005/006 工作区建两条新旅程与两组回归 fixture/源包/许可和测试target；消费058/AG023正式AV源，不另建编译器，不重写回归样例玩法。建立 V-JOURNEY-NOTES / V-JOURNEY-VILLAGE 样例。 [AC-01/02]
- [x] T-03 / work（T-02）实现§5本包数据流/身份/错误/所有权和实际入口；普通业务仍Auto，组件/语言/renderer复用原owner。连接新建页、引导、App 筛选和 2D 对话任务，记录每个接受版本与仓外复现序列。 [AC-02/04、AC-09]
- [x] T-04 / work（T-03）实际操作App/Game，人工↔AI修改→验证/预览/接受→保存/undo/重开；冷A→B源包与坏资源/SDK恢复，原轨迹和6→0独立判定。执行 V-JOURNEY-NOTES / V-JOURNEY-VILLAGE。 [AC-02/03/04、AC-09]
- [x] T-05 / work（T-03/04）完成原source/资源/SDK/oracle与真实UI/工程隔离/重开旅程，冻结公开协议/产品收据与未来端差额。 [AC-01/03/04]
- [x] T-06 / work（T-01..05）冻结受影响职责/consumer并集和health/格式/计时/真实执行数字/SD；required未跑保持阻塞。 [AC-05]
- [x] T-07 / review（全部work/停写冻结）独立上下文同树逐AC/Case/遗漏/延期/权限/错误/源/Spec核证；不能采信Agent自报或mock代真实产品。 [AC-06]
- [x] T-08 / merge（T-07 pass）正式合入/只落实证AV Spec/归档，摘要折Plan后全输出对账/自有scope/fresh guard clean清树分支；保未来端owner不签三端。 [AC-07/08]

唯一实施树拟`D:/autostack/.wt/forge-003/auto-forge`，分支`codex/plan-forge-003-dev`，未创建。跨仓同组兄弟/正式SDK按owner现规约解析，禁止junction/symlink；材料唯一自有scope拟`D:/autostack/plan-artifacts/plan-003/auto-forge/`，不混同其他仓同号scope，merge只清本owner目录。实施时再登记材料和任务。

## 9. 复审记录

r1 历史预检（2026-11-17 跨仓批次，不计入 V2 任务统计）：编号/目录/元数据/0–10节/AC与Case映射/旧成果具体复用/Spec owner/阶段依赖和新增本地链接已静态核对；8新Plan共74任务，阶段DAG无环。四仓`git diff --check`文档检查通过；没有运行拟议测试命令，不能用本条替代未来独立产品复审。

2026-11-17 stage:new / PLAN-003 r1 / outcome:pass（可审阅的规划合同，不是实现/独立产品review PASS） / 当前0/8、drafting。source路径/原owner/最小接口/数据与类型/区分case/AC/任务/SD和阶段边界已列；所有拟新命令/fixture/API/模型验证未执行。next:未来明确实施指令且所用正式输入齐时按T-01执行；本轮不自动work、不派agent、不建树或目标。

2026-12-13 · stage: new · PLAN-003 r2 · outcome: pass（规划静态检查）。依据 V2 交互 §1–5 与架构 §6–7。r1 记录仅作历史，0 项已执行。next: work，实施启动时 T-01 核 §5 最小输入。
2026-12-13 · stage: review/merge · PLAN-003 r3 · outcome: pass。实证完成 `forge.source-package/1`、`TopdownAvSession`、`crates/forge-app/src/journey.rs` 与 `plan003_journey` 8/8（含真实 LLM 与 AV 执行），workspace 33/33 通过、clippy 与 fmt 零警告；已沉淀 `docs/specs/av-app-and-game-creation.md` 与 `docs/specs/product-acceptance.md`（`FORGE-AV-CREATOR/1`，诚实保留 AC/A2R 为 `NOT_RUN`），归档至 `docs/plans/archive/003-app-and-game-av-creation-journeys.md`。

## 10. 待澄清事项

不再把本包增量统称“待后继立项”；责任已由本合同明确。T-01只核实际源漂移/具体适配/版本与等价实现，T-02所需机制不能支撑最低合法样本时给真实反证needs_replan，不缩源/oracle或偷偷回旧引擎。共享语言/ABI公共支持改变须沿原owner设计/版本交接。规划不是实施授权；缺正式接口/工具/平台/真实模型时具名阻塞，不要求本轮用户重复确认已定产品方向。
