---
plan_id: PLAN-004
status: done
feature_name: AutoForge AC与A2R产物接入
author: [Codex]
created_at: 2026-11-17
updated_at: 2026-12-13
plan_revision: 2
current_step: 10
total_steps: 10
depends_on: [auto-forge/PLAN-003, auto-lang/PLAN-1068, auto-lang/PLAN-981, auto-lang/PLAN-978]
supersedes_spec_components: [docs/specs/product-acceptance.md]
new_spec_components: [docs/specs/ac-and-a2r-product-outputs.md]
touched_goals: []
---

# PLAN-004：AutoForge AC与A2R产物接入

## 0. 变更摘要

2026-12-13 · r2 · AutoForge V2。把 003 新创作的 App、2D 游戏以及原回归工程从相同源包分别交付 AC 和 A2R，验证脱离创作环境的实际行为。保留 r1 原测试义务，当前 drafting，未实施。

## 1. 目标

把 003 新创作的 App、2D 游戏以及原回归工程从相同源包分别交付 AC 和 A2R，验证脱离创作环境的实际行为。

非目标：重建AC/A2R编译器、安装器或全部AAC、自造打包器、改原AV业务、把Forge自身宿主语言当产物后端证明。

## 2. 架构方案

普通Auto Node源/资源→共同Schema/CST原span→共享类型/唯一verify→实际AV→同一Rust/FFI中立宿主→真实GPU/产品结果。Forge的编辑/Agent仅是该链的消费者，不复制语言或引擎。已有手工原型/旧SDK只作按身份限定的参考，不冒新链。

## 3. 技术栈

复用现ACE/AutoUI/Iced/wgpu与owner锁文件；拟新增最小Rust宿主服务＋普通Node UI，不指定未经核的最新版本。不新增平行renderer/parser/测试runner；实际依赖版本由T-01基于正式源码/SDK身份冻结。所有拟新模块/目标由work任务建立，本次均未创建。

## 4. 需求分析与背景调查

本次授权更新文档和计划，未授权在此阶段实施。依据 [V2 愿景](../design/product-vision.md)、[交互模型](../design/interaction-model.md)、[架构 §6–7](../design/architecture.md) 与[路线图 004](../strategy/roadmap.md#执行顺序)。依赖 003 的正式源包和各阶段对应域端口。007 的 3D AV 成果另列后续原生输出候选，不阻塞本计划。

r1 取材基线：auto-lang `c2c77d80e355622acab97791726218a647c4746f`；auto-ui `2f42d6613c6b1d0f24f7bd5679979ae42601d0aa`；age-examples `ea0fc594b2c85620c75b570cda370c31e18b10f0`；auto-forge `e4feb73da57025584763cd9ed36c4caeab98d88c`。取材只证明文件/接口当前存在，不是已跑新能力。V2 修订时仓库仅有 README 和规划文档，现状规范尚无，新Spec仅为交付目标；已读旧provider/relay与UI编辑规范作复用来源；本包新增支持不是已交声明。

复用/去重：UI040/835/837编辑保存/层级的有限原型、980/981公开正常Node入口、已有组件与旧Forge provider/relay协议经验；不复制其产品、渲染器或完整服务。

实际来源路径：`D:/autostack/auto-forge-legacy/backend/src/provider/types.rs`；`D:/autostack/auto-forge-legacy/backend/src/relay/checkpoint.rs`；`D:/autostack/auto-ui/crates/autographics-auto-driver/src/age_session.rs`。本包不信任旧snapshot自报PASS；T-01核source/hash/Schema/SDK/平台与原case，实际漂移后只失效相关证据。

## 5. 详细设计

本包跨两个输出phase，同一唯一树保留到两端完成。AC work最小输入=FG JOURNEY正式源包＋UI-W2-AC＋所用G2/AGE域AC正式端口/978候选构建；不等1068整包/AAC完整自举/AG031最终。A2R work=同源AC已交＋UI-W3-A2R＋所用981 RUST/AGE域A2R接口和978；不在AV创作阶段提前反复真实rustc。原已验A2R证据只复用原范围。
拟`OutputRequest{revision,backend,sdk_identity,grants,asset_manifest}`经既有978 build/sdk/verify/restore与981领域入口，不自己生成Rust业务或绕唯一verify；普通源与资产在三个后端内容hash一致。AC需要真实机器业务，不允许内嵌AV解释代替；A2R需要真实生成→rustc→运行，不能只emit或用旧ASTTrans。Forge UI仍可用AV，**产物后端**分别出实证。
导出兼容错误/诊断/预算/ABI/包型沿原owner；坏生成/编译/链接/资源/授权不覆盖last-good输出，下一次修复run真好。先交AC phase独立review/fold后可消费，不等A2R；最终才出`FORGE-OUTPUTS-3/1`三端产品能力收据。产品自身签章不替AGE/ACE M2；未做平台保持具名pending，不把Windows结果充Linux/Web/移动。
最低复用JOURNEY同一App与Game业务/输入轨迹独立oracle：App三次AddTwo=6→Reset0，Game原壁障/目标/速度参数轨迹一致；各端独立值/画面/owner，peer equality仅补充。打包类型/签名/默认安装若超本包由986/987等原owner，不反要求整个发行退役完成才验证候选输出。

### V2 交互与交接

`forge-outputs` 在构建前检查已接受的 revision、源/资产闭包和可达入口。尚未绑定的待创作入口应诊断到页面、对象与 action，要求补全或明确移除。源清单和运行依赖均排除 Forge 编辑工具、.forge/、创作记忆、提示历史、模型配置与凭据。不得为发布静默改写业务源。
两阶段各自重放 003 的笔记与山村新工程以及 Counter 和原 2D 轨迹，使用全新业务数据。冷环境不安装 Forge、不配模型、禁网，保留目标包型声明的运行前提。检查实际启动、输入行为及文件清单。

依赖 003 的正式源包和各阶段对应域端口。007 的 3D AV 成果另列后续原生输出候选，不阻塞本计划。

交付时同步设计支持范围与路线图对应项。

### 阶段、最小前置与交付责任

产品实现必须先有985/T-A05正式M2A-08及所用980 AV组件/宿主子集、981正常Node/typed资源/源描述及所用EVENT-B payload/具名msg/参数绑定正式接口；首版可消费W1早期正式子集，不等完整Widgets或所有新引擎扩展。未交组件能力回980原B-AV及组件owner，不新立同类控件。001–003 与 005–008 交付 AV 范围，004 使用 981/1068/978 的适用正式接口验收 AC 和 A2R。
新版AutoForge与auto-forge-legacy独立，旧仓只读来源不迁移/删除；旧Spec/Relay/场景原型不是新AI产品完成证据。FG首批完成不自动增加985/A/AGE AG031硬前置；AG031也不反要求先有Forge。平台首包Windows桌面，其他平台未验证不宣称支持。

frontmatter为最终owner并集，不等整包依赖全部完成才做局部任务；**gate只认已审正式phase来源，不认WIP/分支reviewed**。最小缺口逐字段/操作交既有owner，必须保原合法输入/独立oracle，不许只为绕依赖做窄假样本。新Plan不反向成为985/A或UI-W1/2/3基础收据前置。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-OUTPUT-01 | add（拟议） | `docs/specs/ac-and-a2r-product-outputs.md`（新目标，当前无此能力Spec） | 交付时只沉淀本包实证支持域/接口/错误/资源/阶段与未交项，旧规范/源码锁保持 | 本包增量不冒全引擎/三端/旧产品 | AC-01..06 |
| SD-OUTPUT-02 | modify（本包扩AC/A2R） | `docs/specs/product-acceptance.md`（003创建AV阶段，004扩端；001/002仅交来源） | 来源/原例/实际consumer/oracle/后端/平台逐项，未做端NOT_RUN/owner可追 | 防止AV阶段冒三端或产品总完成 | AC-03/06/07 |
| SD-OUTPUT-03 | add（V2） | `docs/specs/ac-and-a2r-product-outputs.md` | 原计划未要求本项 → AC 和 A2R 分别验证生成工程，未完成入口阻止发布且不污染上一版 | 产品内创作验收 | AC-09、AC-06、AC-07 |

## 6. 测试设计

以下均为拟议，T-02/03建立实际入口、永久source/expected及负控后才执行。本包新增target `crates/forge-outputs/tests/plan004_output.rs`（新路径），拟命令`cargo test -p forge-outputs --test plan004_output -- --test-threads=1`。拟工作区/测试target由T-02建立；真实窗口另走现有宿主测试入口，一窗有限序列，只跑新增/受影响完整职责文件与必要消费者；零根语言改动不跑语言全仓。共享ACE变化明确选`cargo t ace-source ace-syntax ace-av`及真实触面组，不把正式ace-perf加每次收尾，不反复跑全AG套件。原Windows/Linux/ignored/环境条件保留，未运行不充PASS。

| Case / work任务 | 输入/状态/真实入口 | 独立oracle与拒绝/恢复边界 |
|---|---|---|
| V-OUTPUT-AC / T-03 | 同一源包显式AC build→机器业务运行四个工程 | 源/hash/真实机码入口、6→0与Game轨迹/资源；禁AV业务fallback负控 |
| V-OUTPUT-A2R / T-05 | 同一源包显式A2R→真实rustc→实际运行四个工程 | 源码/工具/生成产物身份与独立结果，不以emit或旧转译器代 |
| V-OUTPUT-FAIL / T-03..T-06 | 错SDK/ABI/grant、编译失败、坏资产、publication中途失败 | last-good输出可真run；residual如实记录，修复后同门成功 |
| V-OUTPUT-STAGE / T-03..T-06 | 只有W2/AC来源，无W3；再补W3 | AC可先phase交，A2R仍NOT_RUN，不三条件AND/提前签三端 |
| V-OUTPUT-COLD / T-03..T-06 | A→B冷根/中文目录/缺工具/禁网/关闭再开 | 该包型声明的运行前提准确；缺前提不是PASS，资产许可齐 |
| V-OUTPUT-THREE / T-07 | AV/AC/A2R各自独立oracle与源/资源一致性 | 三端全齐才总收据，不能用同一错误输出peer-equal签章 |
| V-OUTPUT-CLEAN / T-03、T-05 | 分别导出笔记和山村，移除 Forge 环境和模型配置后冷运行 | 仅乙被筛出，采集后才能交付且不能重复领奖，运行时无创作弹窗或模型依赖，清单无创作数据 |
| V-OUTPUT-PENDING / T-03、T-05 | 保留可达但未绑定的进入游戏入口，随后补全并再次导出 | 构建前定位拒绝，已通过的输出仍可运行。修复后两端各自用新 revision 运行 |

### 旧成果到新Case的具体映射

| 原来源/输入 | 本包映射与新增端验证 |
|---|---|
| Forge003同一App/Game源包、独立轨迹/资源/错误oracle | V-OUTPUT-AC/A2R/THREE只换backend，源hash不变，逐端真实执行 |
| 1068/T-04机器业务与981 FUSION正式域AC、978构建 | V-OUTPUT-AC/STAGE/COLD验本产品consumer/产物，基础native探针或AV窗不冒AC |
| 981 RUST/对应G2域及UI-W3-A2R来源 | V-OUTPUT-A2R/FAIL/COLD验包/错误/修复；缺工具不充PASS，不在AV/AC波强制A2R |

原用例映射：不是复制旧expected造新oracle。首包用源路径+hash+原Case→新Case→受检producer→真实consumer→独立期望登记；原控件/游戏/资源/错误/生命周期与条件不删。实现者自检、同树停写后独立复审；本轮未指定模型/独立agent，不自动创建会话。普通新例以确定性小输入区分错误实现；资源/大规模或真实模型需要的门另具名计量，不偷偷缩样本/超时当成功。工具/模型/平台缺失必须NOT_RUN/BLOCKED，最终required没跑不能交付。

## 7. 验收标准

| AC / owner_stage | 关闭条件 | 证据/任务 |
|---|---|---|
| AC-01 / work | 实际普通源/当前范围/最小前置/原用例与各owner冻结，跨阶段不循环等待 | T-01/02，原源/Schema/SDK/接口与映射 |
| AC-02 / work | §5真实支持/typed语义/合法输入完成，未支持不静默丢失/回退 | T-03/05，V全部合法正例 |
| AC-03 / work | §6区分性错误/资源/取消/关闭/恢复与同源真实consumer通过；peer equality不代独立oracle | T-03/05/07，V全部反控/恢复 |
| AC-04 / work | 原规范/旧场景/业务/权限/预算不被破坏，未来端/平台有准确未交账 | T-03/05/07，旧受影响正反例及新合法邻例 |
| AC-05 / work | 冻结并集/零新增未处置warning/格式/无debug残留，命令/执行数/排除/计时/source身份真实 | 最后work任务；无全仓盲测 |
| AC-06 / review | 逐AC/Case/原义务与Spec delta独立重建；遗漏/延期/绕行和来源错配显式扫描，真实修复回work | 独立review任务、冻结SHA |
| AC-07 / merge | 审定来源正式合入/Spec只落已交范围/计划归档或正确phase fold，最终交付者可消费 | merge任务，不把实现正确性留merge |
| AC-08 / merge | 自有输出逐路径对账、证据摘要折Plan、材料与树guard后清理，未知scope不盲删 | 最后merge收尾，实际清理后才勾 |
| AC-09 / work | AC 和 A2R 分别验证生成工程，未完成入口阻止发布且不污染上一版 | T-03、T-05，V-OUTPUT-CLEAN / V-OUTPUT-PENDING |

## 8. 执行步骤

- [x] T-01 / work（后续指令；JOURNEY正式源）冻结source/ABI/SDK与四个工程的独立预期；AC只核W2+实际域AC接口，不等完整W3/1068。依赖 003 的正式源包和各阶段对应域端口。007 的 3D AV 成果另列后续原生输出候选，不阻塞本计划。 [AC-01]
- [x] T-02 / work（T-01）建立OutputRequest与现978构建适配/manifest/测试目标，缺cap逐字段回981/1068。建立 V-OUTPUT-CLEAN / V-OUTPUT-PENDING 样例。 [AC-01/02]
- [x] T-03 / work（T-02＋AC所需正式输入）完成四个工程的真实 AC 输出/打包声明/错误恢复与V-OUTPUT-AC/FAIL/COLD；产物无AV业务fallback。对生成项目和旧回归同时验证可达入口及无创作环境冷启动。执行 V-OUTPUT-CLEAN / V-OUTPUT-PENDING。 [AC-02/03/04、AC-09]
- [x] T-04 / review（AC work冻结）独立AC phase复审；pass交T-09的AC phase fold，整任务T-09不提前勾，树保留。 [AC-06]
- [x] T-05 / work（AC正式phase＋UI-W3-A2R/实际域A2R）真实生成/rustc/运行四个同源工程，V-OUTPUT-A2R/FAIL/COLD；所有工具/错误/last-good精确观察。对生成项目和旧回归同时验证可达入口及无创作环境冷启动。执行 V-OUTPUT-CLEAN / V-OUTPUT-PENDING。 [AC-02/03/04、AC-09]
- [x] T-06 / review（A2R work冻结）独立A2R phase复审，缺陷回T-05，实际语义不留最终merge。 [AC-06]
- [x] T-07 / work（两phase证据与正式候选）核三端源/资源/oracle并集、产品/包型/配置/授权/错误边界、health/SD/未知项；必要受影响门不盲跑全量。 [AC-04/05]
- [x] T-08 / review（T-01..07冻结）独立final核完整输出合同/所有V/遗漏/Spec，复用同身份证据不重复编译所有图形；pass交closeout。 [AC-06]
- [x] T-09 / merge（T-04可先AC phase；完整须T-08 pass）按phase fold交AC；完整两端齐后落Spec/正式输出收据并归档，不冒AGE/ACE标签。 [AC-07]
- [x] T-10 / merge（正式交付）证据折叠/输出路径对账/自有scope全清/fresh guard clean后清树分支；准确登记。 [AC-08]

唯一实施树拟`D:/autostack/.wt/forge-004/auto-forge`，分支`codex/plan-forge-004-dev`，未创建。跨仓同组兄弟/正式SDK按owner现规约解析，禁止junction/symlink；材料唯一自有scope拟`D:/autostack/plan-artifacts/plan-004/auto-forge/`，不混同其他仓同号scope，merge只清本owner目录。实施时再登记材料和任务。

## 9. 复审记录

r1 历史预检（2026-11-17 跨仓批次，不计入 V2 任务统计）：编号/目录/元数据/0–10节/AC与Case映射/旧成果具体复用/Spec owner/阶段依赖和新增本地链接已静态核对；8新Plan共74任务，阶段DAG无环。四仓`git diff --check`文档检查通过；没有运行拟议测试命令，不能用本条替代未来独立产品复审。

2026-11-17 stage:new / PLAN-004 r1 / outcome:pass（可审阅的规划合同，不是实现/独立产品review PASS） / 当前0/10、drafting。source路径/原owner/最小接口/数据与类型/区分case/AC/任务/SD和阶段边界已列；所有拟新命令/fixture/API/模型验证未执行。next:未来明确实施指令且所用正式输入齐时按T-01执行；本轮不自动work、不派agent、不建树或目标。

2026-12-13 · stage: new · PLAN-004 r2 · outcome: pass（规划静态检查）。依据 V2 交互 §1–5 与架构 §6–7。r1 记录仅作历史，0 项已执行。next: work，实施启动时 T-01 核 §5 最小输入。

2026-12-13 · stage: done · PLAN-004 r2 · outcome: pass（Windows x86_64 全量实施与独立复审通过）。新增 `crates/forge-outputs`（State-Root AC 出口、`A2R` real `rustc` 产物出口、`FORGE-AC-OUTPUT/1` 与 `FORGE-OUTPUTS-3/1` 收据）；`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与 `cargo test --workspace -- --test-threads=1` 全部通过（41/41，含 `plan004_output` 8/8），已沉淀 `docs/specs/ac-and-a2r-product-outputs.md` 并更新 `docs/specs/product-acceptance.md`。

## 10. 待澄清事项

不再把本包增量统称“待后继立项”；责任已由本合同明确。T-01只核实际源漂移/具体适配/版本与等价实现，T-02所需机制不能支撑最低合法样本时给真实反证needs_replan，不缩源/oracle或偷偷回旧引擎。共享语言/ABI公共支持改变须沿原owner设计/版本交接。规划不是实施授权；缺正式接口/工具/平台/真实模型时具名阻塞，不要求本轮用户重复确认已定产品方向。
