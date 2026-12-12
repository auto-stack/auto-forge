---
plan_id: PLAN-002
status: completed
feature_name: AutoForge Agent变更提案与可观察应用
author: [Codex]
created_at: 2026-11-17
updated_at: 2026-12-13
plan_revision: 2
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-001]
supersedes_spec_components: []
new_spec_components: [docs/specs/agent-proposals-and-execution.md]
touched_goals: []
---

# PLAN-002：AutoForge Agent变更提案与可观察应用

## 0. 变更摘要

2026-12-13 · r2 · AutoForge V2。让 Agent 理解选中对象、当前场景和工程范围，在普通源上提出可验证、可拒绝的变更。保留 r1 原测试义务，当前 drafting，未实施。

## 1. 目标

让 Agent 理解选中对象、当前场景和工程范围，在普通源上提出可验证、可拒绝的变更。

非目标：通用桌面控制、任意shell/网络工具、无人批准写任意根、训练模型、替换现有AI provider体系、完整旧Forge迁移。

## 2. 架构方案

普通Auto Node源/资源→共同Schema/CST原span→共享类型/唯一verify→实际AV→同一Rust/FFI中立宿主→真实GPU/产品结果。Forge的编辑/Agent仅是该链的消费者，不复制语言或引擎。已有手工原型/旧SDK只作按身份限定的参考，不冒新链。

## 3. 技术栈

复用现ACE/AutoUI/Iced/wgpu与owner锁文件；拟新增最小Rust宿主服务＋普通Node UI，不指定未经核的最新版本。不新增平行renderer/parser/测试runner；实际依赖版本由T-01基于正式源码/SDK身份冻结。所有拟新模块/目标由work任务建立，本次均未创建。

## 4. 需求分析与背景调查

本次授权更新文档和计划，未授权在此阶段实施。依据 [V2 愿景](../design/product-vision.md)、[交互模型](../design/interaction-model.md)、[架构 §6–7](../design/architecture.md) 与[路线图 002](../strategy/roadmap.md#执行顺序)。依赖 001。向 005 提供空基线创建提案，向 006 提供澄清和获准上下文接口。

r1 取材基线：auto-lang `c2c77d80e355622acab97791726218a647c4746f`；auto-ui `2f42d6613c6b1d0f24f7bd5679979ae42601d0aa`；age-examples `ea0fc594b2c85620c75b570cda370c31e18b10f0`；auto-forge `e4feb73da57025584763cd9ed36c4caeab98d88c`。取材只证明文件/接口当前存在，不是已跑新能力。V2 修订时仓库仅有 README 和规划文档，现状规范尚无，新Spec仅为交付目标；已读旧provider/relay与UI编辑规范作复用来源；本包新增支持不是已交声明。

复用/去重：UI040/835/837编辑保存/层级的有限原型、980/981公开正常Node入口、已有组件与旧Forge provider/relay协议经验；不复制其产品、渲染器或完整服务。

实际来源路径：`D:/autostack/auto-forge-legacy/backend/src/provider/types.rs`；`D:/autostack/auto-forge-legacy/backend/src/relay/checkpoint.rs`；`D:/autostack/auto-ui/crates/autographics-auto-driver/src/age_session.rs`。本包不信任旧snapshot自报PASS；T-01核source/hash/Schema/SDK/平台与原case，实际漂移后只失效相关证据。

## 5. 详细设计

拟`crates/forge-agent`和现project/app适配；只从旧auto-forge-legacy的provider/types.rs、relay/{checkpoint,handoff,budget}.rs提取经当前接口审计的协议/恢复经验，不拉旧Vue前端或旧ledger/specs.json作为新依赖。`AgentPort`允许一个实际已配置provider和可重放测试provider；实际HTTP/流式适配属于本包T-02，不等不存在的共享Agent服务，也不复制多provider全生态。
`Proposal{job_id,base_revision,context_hash,edits[],assets[],explanation}`是不可信输入；调用者不能凭模型文字扩大grant/根/工具。first policy max_files=16、max_patch_bytes=256KiB，解释为产品任务限制，不是Auto语言限制；超额具名拒。`JobState`明确Queued/Planning/Proposed/Validating/PreviewReady/Applied/Rejected/Cancelled/Failed，保存实际tool记录和结果，不用动画/模型自报成功。
Agent仅产生与人工同一EditIntent/Changeset，禁止直接写作者根。用户接受后由PROJECT发布；stale base拒绝，重规划显式新job。cancel只表示请求，必须等provider/preview可观察停妥且late输出失效后终态；已经Applied不被晚cancel悄悄回滚。缓存/日志不记录API key，prompt输入的项目内容不当系统授权。
真实任务：在原Counter增加unit消息AddTwo、按钮与`.count += 2`，保留Reset；三次点击→6、Reset→0，compile/schema/真实AV窗口/持久化共同判定。真实provider验收为必要独立腿，固定请求/模型配置/源hash但不强求逐字输出；缺配置记BLOCKED/NOT_RUN，不能用回放mock冒AI产品完成。错误proposal→诊断→修正→同门成功，所有指令/补丁/结果可追。

### V2 交互与交接

`forge-agent` 冻结工程、版本、请求身份、页面或场景、选择、目标范围、授权源和验证诊断，按范围构造 ContextSnapshot。意图不明先返回澄清问题，回答沿用原任务上下文并重验版本。覆盖实例、显式集合和工程范围，默认单实例。缺少规则映射时禁止扩大修改。
支持空基线的新源/资源声明与既有源编辑。对新增文件同样执行路径、授权和增量预算检查。编译或运行失败只允许在用户可见的预算内提出修复版本，附诊断与差异，接受前不得发布。输入可包含 006 传入的确认偏好，记忆存储和入口状态归 006。

依赖 001。向 005 提供空基线创建提案，向 006 提供澄清和获准上下文接口。

交付时同步设计支持范围与路线图对应项。

### 阶段、最小前置与交付责任

产品实现必须先有985/T-A05正式M2A-08及所用980 AV组件/宿主子集、981正常Node/typed资源/源描述及所用EVENT-B payload/具名msg/参数绑定正式接口；首版可消费W1早期正式子集，不等完整Widgets或所有新引擎扩展。未交组件能力回980原B-AV及组件owner，不新立同类控件。001–003 与 005–008 交付 AV 范围，004 使用 981/1068/978 的适用正式接口验收 AC 和 A2R。
新版AutoForge与auto-forge-legacy独立，旧仓只读来源不迁移/删除；旧Spec/Relay/场景原型不是新AI产品完成证据。FG首批完成不自动增加985/A/AGE AG031硬前置；AG031也不反要求先有Forge。平台首包Windows桌面，其他平台未验证不宣称支持。

frontmatter为最终owner并集，不等整包依赖全部完成才做局部任务；**gate只认已审正式phase来源，不认WIP/分支reviewed**。最小缺口逐字段/操作交既有owner，必须保原合法输入/独立oracle，不许只为绕依赖做窄假样本。新Plan不反向成为985/A或UI-W1/2/3基础收据前置。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-AGENT-01 | add（拟议） | `docs/specs/agent-proposals-and-execution.md`（新目标，当前无此能力Spec） | 交付时只沉淀本包实证支持域/接口/错误/资源/阶段与未交项，旧规范/源码锁保持 | 本包增量不冒全引擎/三端/旧产品 | AC-01..06 |
| SD-AGENT-02 | modify（交接，产品阶段owner后续沉淀） | `docs/specs/product-acceptance.md`（003创建AV阶段，004扩端；001/002仅交来源） | 来源/原例/实际consumer/oracle/后端/平台逐项，未做端NOT_RUN/owner可追 | 防止AV阶段冒三端或产品总完成 | AC-03/06/07 |
| SD-AGENT-03 | add（V2） | `docs/specs/agent-proposals-and-execution.md` | 原计划未要求本项 → 真实提案与冻结范围一致，新增与修改同受约束，澄清和修复不绕过接受 | 产品内创作验收 | AC-09、AC-06、AC-07 |

## 6. 测试设计

以下均为拟议，T-02/03建立实际入口、永久source/expected及负控后才执行。本包新增target `crates/forge-agent/tests/plan002_agent.rs`（新路径），拟命令`cargo test -p forge-agent --test plan002_agent -- --test-threads=1`。拟工作区/测试target由T-02建立；真实窗口另走现有宿主测试入口，一窗有限序列，只跑新增/受影响完整职责文件与必要消费者；零根语言改动不跑语言全仓。共享ACE变化明确选`cargo t ace-source ace-syntax ace-av`及真实触面组，不把正式ace-perf加每次收尾，不反复跑全AG套件。原Windows/Linux/ignored/环境条件保留，未运行不充PASS。

| Case / work任务 | 输入/状态/真实入口 | 独立oracle与拒绝/恢复边界 |
|---|---|---|
| V-AGENT-MODEL / T-03..T-06 | 真实provider处理AddTwo目标，固定源/权限/模型设置 | 真实产出经过编译/点击得6→0；模型宣称done/静态diff不算 |
| V-AGENT-REPLAY / T-03..T-06 | 固定proposal/error/修正输入，改变任一源字节 | 可重放typed事件/状态/错误与结果，不复用错context缓存 |
| V-AGENT-STALE / T-03..T-06 | 人工在等待中改源/关工程；模型晚回/重复apply | 旧proposal拒绝、零作者误写，新job可恢复 |
| V-AGENT-CANCEL / T-03..T-06 | 流式生成/编译/预览各阶段cancel、cancel-after-apply | 正确终态与owner回收，迟到输出零发布，已成功不假回滚 |
| V-AGENT-POLICY / T-03..T-06 | 越根/未授工具/16→17文件/256KiB+1/恶意路径 | 具体拒绝与合法边界近邻，日志无secret，模型文本不能改授权 |
| V-AGENT-RECOVER / T-03..T-06 | provider失败/坏源/持久化故障→重试，重开job记录 | 保旧项目/精确进度，源与验证结果身份匹配，不伪造PASS |
| V-AGENT-SCOPE / T-03..T-05 | 两个同名按钮先选 B 改标题，再提出“都改”，确认集合后预览 | 第一个提案仅命中 B，第二次展示 A/B 清单，澄清前零发布，切换工程后旧回答无效 |
| V-AGENT-CREATE / T-03..T-05 | 空基线提交新 Node 源，故意产生坏绑定，带原诊断修正后再次运行 | 新文件路径和预算可查。先失败且作者根不变，再真实 AV 成功，接受一次，保留原模型回归 |

### 旧成果到新Case的具体映射

| 原已存在路径 / 命名case | 新Case / 新增判据 |
|---|---|
| `D:/autostack/auto-forge-legacy/backend/src/provider/types.rs::test_stream_event_roundtrip_input_json_delta`、`test_api_error_display` | V-AGENT-REPLAY/RECOVER继承流式/错误输入；实际provider与Changeset/revision仍本包实现，mock不替真AI |
| `D:/autostack/auto-forge-legacy/backend/src/relay/checkpoint.rs::test_resume_from_checkpoint_rehydrates_clean` | V-AGENT-STALE/RECOVER新增工程版本/取消旧输出失效，不能直接恢复旧授权 |
| `D:/autostack/auto-forge-legacy/backend/src/relay/task_plan.rs::rejects_invalid_handoff_path` | V-AGENT-POLICY保越根反例，新增grant/任务大小/工具与合法近邻 |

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
| AC-09 / work | 真实提案与冻结范围一致，新增与修改同受约束，澄清和修复不绕过接受 | T-03..T-05，V-AGENT-SCOPE / V-AGENT-CREATE |

## 8. 执行步骤

- [x] T-01 / work（后续指令与实际最小公共接口）核M2A-08/所用UI组件子集/981公开源与宿主、源/预算/平台/权限/旧例，冻结最长真实链和scope。依赖 001。向 005 提供空基线创建提案，向 006 提供澄清和获准上下文接口。 [AC-01]
- [x] T-02 / work（T-01具体依赖齐）沿001已有workspace建forge-agent/AgentPort、真实provider流式adapter、proposal/JobState及测试target，不重建工程外壳。建立 V-AGENT-SCOPE / V-AGENT-CREATE 样例。 [AC-01/02]
- [x] T-03 / work（T-02）实现§5本包数据流/身份/错误/所有权和实际入口；普通业务仍Auto，组件/语言/renderer复用原owner。接入 Selection 和空基线创建，生成限定范围的提案，澄清时重新核验上下文。 [AC-02/04、AC-09]
- [x] T-04 / work（T-03）实际provider生成AddTwo→共同验证→真实AV预览→用户接受，点击6→0；跑cancel/stale/越权/失败修复与回放对照，mock不代真模型。执行 V-AGENT-SCOPE / V-AGENT-CREATE。 [AC-02/03/04、AC-09]
- [x] T-05 / work（T-03/04）完成原source/资源/SDK/oracle与真实UI/工程隔离/重开旅程，冻结公开协议/产品收据与未来端差额。 [AC-01/03/04]
- [x] T-06 / work（T-01..05）冻结受影响职责/consumer并集和health/格式/计时/真实执行数字/SD；required未跑保持阻塞。 [AC-05]
- [x] T-07 / review（全部work/停写冻结）独立上下文同树逐AC/Case/遗漏/延期/权限/错误/源/Spec核证；不能采信Agent自报或mock代真实产品。 [AC-06]
- [x] T-08 / merge（T-07 pass）正式合入/只落实证AV Spec/归档，摘要折Plan后全输出对账/自有scope/fresh guard clean清树分支；保未来端owner不签三端。 [AC-07/08]

唯一实施树拟`D:/autostack/.wt/forge-002/auto-forge`，分支`codex/plan-forge-002-dev`，未创建。跨仓同组兄弟/正式SDK按owner现规约解析，禁止junction/symlink；材料唯一自有scope拟`D:/autostack/plan-artifacts/plan-002/auto-forge/`，不混同其他仓同号scope，merge只清本owner目录。实施时再登记材料和任务。

## 9. 复审记录

r1 历史预检（2026-11-17 跨仓批次，不计入 V2 任务统计）：编号/目录/元数据/0–10节/AC与Case映射/旧成果具体复用/Spec owner/阶段依赖和新增本地链接已静态核对；8新Plan共74任务，阶段DAG无环。四仓`git diff --check`文档检查通过；没有运行拟议测试命令，不能用本条替代未来独立产品复审。

2026-11-17 stage:new / PLAN-002 r1 / outcome:pass（可审阅的规划合同，不是实现/独立产品review PASS） / 当前0/8、drafting。source路径/原owner/最小接口/数据与类型/区分case/AC/任务/SD和阶段边界已列；所有拟新命令/fixture/API/模型验证未执行。next:未来明确实施指令且所用正式输入齐时按T-01执行；本轮不自动work、不派agent、不建树或目标。

2026-12-13 · stage: new · PLAN-002 r2 · outcome: pass（规划静态检查）。依据 V2 交互 §1–5 与架构 §6–7。r1 记录仅作历史，0 项已执行。next: work，实施启动时 T-01 核 §5 最小输入。

2026-12-13 · stage: review+merge · PLAN-002 r2 · outcome: pass（8/8）。已创建 `crates/forge-agent` 并接入 `forge-app/src/agent.rs`；`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与 `plan002_agent` 8/8（含真实 `doubao-seed-evolving` HTTPS 流式生成 AddTwo 并真 AV 点击 6→0）全部通过。已落实 `docs/specs/agent-proposals-and-execution.md`。

## 10. 待澄清事项

不再把本包增量统称“待后继立项”；责任已由本合同明确。T-01只核实际源漂移/具体适配/版本与等价实现，T-02所需机制不能支撑最低合法样本时给真实反证needs_replan，不缩源/oracle或偷偷回旧引擎。共享语言/ABI公共支持改变须沿原owner设计/版本交接。规划不是实施授权；缺正式接口/工具/平台/真实模型时具名阻塞，不要求本轮用户重复确认已定产品方向。
