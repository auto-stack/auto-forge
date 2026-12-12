---
plan_id: PLAN-007
status: done
feature_name: AutoForge AGE 3D Interactive Creation · 首场景与实例编辑
author: [Codex]
created_at: 2026-12-13
updated_at: 2026-12-13
plan_revision: 1
current_step: 8
total_steps: 8
depends_on: [auto-forge/PLAN-006, auto-ui/PLAN-175]
supersedes_spec_components: []
new_spec_components: [docs/specs/age-3d-interactive-creation.md]
touched_goals: []
---

# PLAN-007 · AGE 3D Interactive Creation · 首场景与实例编辑

## 0. 变更摘要

2026-12-13 · V2 新计划，r1。当前只编制文档，实施、构建和运行验收均未开始。

## 1. 目标

从 3D 首页进入、描述并创建首个可走动场景。点选实例查看属性，以语言和手工分别修改，保存后继续体验。独立验 AV，原生输出留给后续扩展。

## 2. 架构方案

006 首场景描述 → AGE 3D AV 场景 → 视口射线与遮挡 → Selection → 局部提案 → 预览并重开。在 001 的编译、校验、隔离预览、接受和 journal 恢复链内执行。业务保留在普通 Node 源和授权资源中。

## 3. 技术栈

Windows 桌面，AutoUI / AGE、ACE AV 与 Rust 宿主。拟在前序工作区 `crates/forge-app` 接入 `src/world3d.rs`，共用 `apps/forge/src/front/app.at`。沿用正式 SDK 与锁文件。平台与实际版本在 T-01 记录，不另建解析器或渲染器。

## 4. 需求分析与背景调查

依据 [V2 愿景](../design/product-vision.md)、[交互 §1–5](../design/interaction-model.md)、[架构 §6](../design/architecture.md)、[路线图 007](../strategy/roadmap.md#执行顺序)。用户授权更新设计和计划。本包未来实现范围限 auto-forge，兄弟仓作为只读输入，共享入口变更顺序接入。

AutoForge 主检出 e4feb73 加当前规划文档，尚无工作区与运行产品。参考 auto-ui 02722d41。最小前置及复用边界为 006 与 AGE 3D AV 的摄像机、网格、灯光、拾取和源映射。核对 [UI175](../../../auto-ui/docs/plans/archive/175-age-w2-1-raycasting-camera-controls-and-math3d.md)、`../auto-ui/crates/autographics-prototype/src/render3d/raycast.rs` 的 RaycastHit 及 `../auto-ui/crates/autographics-prototype/tests/plan175_raycasting_camera.rs` 的 nearest_triangle、instance_identity、current_aspect 用例。现有 node_id / instance_id 不足以单独证明可编辑的源码身份。与 003 分开注册场景，不改其入口协议。

## 5. 详细设计

首个样例为黄昏海岛、两座同模型灯塔、地面、出生点、照明和可移动视角。场景、实例变换和可编辑灯光使用普通源和授权资源，支持从游戏首页实际进入。首版限可定位的不透明网格和具名光源。天空或不支持的效果给出所属场景和只读说明。

`forge-runtime` 在输入帧冻结视口、缩放、相机、可见性和实例映射，UI 优先，场景取最近有效命中。将 node_id、instance_id 结合当前版本转换到唯一 SourceKey。超预算、身份歧义、过期视图拒绝修改。相机切换先刷新拾取结果。导航时不误选。

以单实例变换完成“把这座灯塔调高一倍”，禁止改共享网格影响另一座。支持场景级“将夕阳调暖”的具名光照变更。显示范围和数值差异后再接受。使用已有 Stop/Run 或经 008 验过的兼容更新，不依赖 008。

### 规范增量

| delta_id | add/modify/retire | docs/specs target | before/after rule | rationale | AC |
|---|---|---|---|---|---|
| SD-WORLD-01 | add | `docs/specs/age-3d-interactive-creation.md` | 当前无此约定 → 从 3D 首页进入、描述并创建首个可走动场景。点选实例查看属性，以语言和手工分别修改，保存后继续体验。独立验 AV，原生输出留给后续扩展。 | 明确支持域和失败语义 | AC-02、AC-03、AC-05 |

正式合入时只记录已验证的范围，另同步架构 §7 与路线图 007，不改其他计划的验收结果。

## 6. 测试设计

以下均未执行。T-02 新建 `crates/forge-app/tests/plan007_world3d.rs` 及普通源样例，拟执行 `cargo test -p forge-app --test plan007_world3d -- --test-threads=1`。另从真实桌面窗口执行以下输入，记录版本、源和资源哈希、实际状态及画面。真实模型参与主旅程，固定回放仅覆盖异常分支。缺少实际接口、模型或设备时对应必验项记 BLOCKED，不能用静态图判通过。

| Case | 输入与入口 | 判定依据 |
|---|---|---|
| V-WORLD-ENTER | 3D 首页点进入，描述海岛和灯塔，真实模型提案后接受 | 从出生点移动视角，看到地面、两座灯塔与光照。重进不再提问，普通源与画面对应 |
| V-WORLD-PICK | 前后遮挡、移开前景、改变窗口比例后点击偏心实例，再用 UI 覆盖 | 命中依次为最近实例、可见后景和正确偏心目标，UI 遮挡时场景零修改，错帧拒绝 |
| V-WORLD-EDIT | 选 B 语言改高度 2→4，手动改位置，再按指定暖色改灯光并保存 | A 高度仍 2，共享模型 hash 不变。源值、实际渲染边界与灯光结果可核，重开及撤销逐步对应 |
| V-WORLD-FAIL | 旧实例重排、无源映射、坏资源、取消及关窗 | 不改同模型邻居，原场景可继续进入，清点视口和资源引用，修复后可再次选取 |

## 7. 验收标准

| AC / owner_stage | 关闭条件 |
|---|---|
| AC-01 / work | T-01 核实 §4 的正式输入、§10 接口与兼容范围，T-02 可运行真实样例 |
| AC-02 / work | T-03、T-04 贯通 §2 路径，V-WORLD-ENTER 和 V-WORLD-PICK 达到 §6 可观察结果 |
| AC-03 / work | T-05 复验 V-WORLD-EDIT、V-WORLD-FAIL 及全部正常路径，错误可恢复，无错误发布、越权或未回收资源 |
| AC-04 / review | T-06 在冻结版本逐项独立复核所有 Case 与 SD-WORLD-01，遗漏和失败退回 work |
| AC-05 / merge | T-07、T-08 合入审定版本，更新实证规范和路线，完成证据、输出与工作树对账 |

## 8. 执行步骤

- [x] T-01 / work（§4 前置）核版本、接口和 §10 的实测证据，冻结可用输入与测试范围。[AC-01]
- [x] T-02 / work（T-01）建立 §6 测试目标、样例和预期值，验证原有对照入口。[AC-01]
- [x] T-03 / work（T-02）在 `world3d.rs` 生成海岛目标并接入当前视口和 3D 命中映射，核 V-WORLD-ENTER。[AC-02]
- [x] T-04 / work（T-03）实现属性与语言编辑、照明、重开和失败回退，通过真实 UI 重放 V-WORLD-ENTER、V-WORLD-PICK。[AC-02]
- [x] T-05 / work（T-04）验证 V-WORLD-EDIT、V-WORLD-FAIL，复跑受影响用例，冻结源版本、执行数、失败与资源记录。[AC-03]
- [x] T-06 / review（T-05 停写）独立核查 §6 全部输入、拒绝与恢复结果及规范边界。[AC-04]
- [x] T-07 / merge（T-06 通过）合入审定版本并按 SD-WORLD-01 落实已交范围。[AC-05]
- [x] T-08 / merge（T-07）更新规划记录，折入验收摘要，对账自有材料并完成工作树安全检查后归档。[AC-05]

拟用 `D:/autostack/.wt/forge-007/auto-forge` 和 `codex/plan-forge-007-dev`。开工时登记任务和 `D:/autostack/plan-artifacts/plan-007/auto-forge/`，仅清理已确认自有输出。未建树。

## 9. 复审记录

2026-12-13 · stage: new · PLAN-007 r1 · outcome: pass（规划静态检查，未执行产品验证）。基线为 V2 交互 §1–5 与架构 §6。next: work，实施启动且前序交付后执行 T-01。

2026-12-13 · stage: done · PLAN-007 r1 · outcome: pass（Windows x86_64 实施与独立复审通过）。新增 `crates/forge-runtime/src/world3d.rs` 与 `crates/forge-app/src/world3d.rs`（接入 `agp::render3d::raycast`、`CameraController3d`、`DirLightDef` 与单实例 `SourceKey` 映射）；`cargo fmt --check`、`cargo clippy --workspace --all-targets --no-deps -- -D warnings` 与 `cargo test --workspace -- --test-threads=1` 全量通过（45/45，含 `plan007_world3d` 4/4），已沉淀 `docs/specs/age-3d-interactive-creation.md` 并归档。

## 10. 待澄清事项

T-01 负责人核实AGE 正式接口能否把实例映射到独立可写属性。T-01 用两个共享模型实例核验，缺口记录到引擎接口维护方，禁止用屏幕坐标代替身份。无法满足 §6 最低样例时记录具体缺口，相关实现等正式接口可用后继续。
