# AutoForge V2 · AC 与 A2R 原生产物输出规范（`docs/specs/ac-and-a2r-product-outputs.md`）

> 2026-12-13 · 由 [PLAN-004](../plans/archive/004-ac-and-a2r-product-output-integration.md) 交付，对应 `SD-OUTPUT-01` 与 `SD-OUTPUT-03`。平台首包已实证范围为 **Windows x86_64**；Linux / Web / Mobile 与 3D 原生产物输出保持未验证/候选状态，不提前宣称支持。

## 1. 支持域与后端出口

`crates/forge-outputs` 从 `forge.source-package/1` 导出冷环境可运行产物，覆盖两类工程形态（`ProductShape`）：
- **Widget 应用 (`WidgetApp`)**：`counter-addtwo`、`notes-favorites`、`village-quest`
- **2D Topdown 游戏 (`Topdown2d`)**：`topdown-2d`（`Scout` + `Lantern` 实例路由）

两类产物后端均设置 `uses_av_fallback = false`：
1. **AC 后端 (`OutputBackend::Ac`, `abi: "ac.mod/1"`)**
   - Widget 应用通过 `ace_native::acmod::build_root` 编译为原生 DLL + `.acmod.json` 收据（State-Root ABI：`acmod.state.size.v1` / `acmod.state.release.v1` / `acmod.field.<ordinal>.v1` / `acmod.text.<ordinal>.v1`，支持 `int`/`bool`/`str` 状态单元）。
   - `Topdown2d` 通过 `AcAssetModule::build_topdown` 与 `AcAssetGuest::open_topdown` 编译并冻结 `Scout`（含 `load_atlas` 挂钩）与 `Lantern` 原生模块及 `.ac-assets.json` 闭环清单；运行期通过 `NeutralGfxHost` 与 `INSTANCE_DISPATCH_SYMBOL`（`dispatch` 与 `dispatch_with_ctx` 双路径）路由实例触碰事件。
2. **A2R 后端 (`OutputBackend::A2r`, `abi: "a2r.mod/1"`)**
   - Widget 应用通过 `ace_a2x_rust::module::assemble_event_program_module` 生成 Rust 模块经真实 `rustc --crate-type cdylib` 编译为原生 DLL + `.a2r.json` 收据。
   - `Topdown2d` 通过 `A2rAssetModule::build_topdown` 编译 `Scout` 与 `Lantern` 原生 DLL 与资产清单，冷运行期由 `A2rAssetGuest` 与 `NeutralGfxHost` 驱动。

## 2. 发布前门禁与负控边界（`SD-OUTPUT-03`）

`OutputRequest` 在任何编译/写入前必须通过 `validate_output_request`：
1. **SDK 身份校验**：仅放行匹配 `SUPPORTED_SDK_VERSION` 的请求；不匹配返回 `GateError::SdkMismatch`。
2. **权限白名单校验**：仅允许 `graphics`、`input`、`age.packages.v1`、`ac.runtime.text.v1`、`fs.read_assets`；诸如 `net` 等越权声明返回 `GateError::GrantDenied`。
3. **源包完整性与资产许可**：复用 `verify_source_package` 核对文件与资产 SHA-256 哈希；缺少许可记录返回 `GateError::MissingAssetLicense`。
4. **可达待创作入口阻塞（Pending Slot Gate）**：源码中若存在可达且未绑定的 `CreationSlot`（如 `slot_bound == false` 且 `EnterGame` / `NewDoc` 处于待绑定状态），构建在编译阶段前拒绝并返回 `GateError::UnboundCreationSlot { page, object, action }`，指导开发者补全绑定或移除入口。
5. **创作环境依赖隔离与冷运行**：最终输出目录严禁包含 `.rs` 临时源码、`.forge/` 目录、`memory.json` 或 API Key/凭据（由 `assert_clean_output_tree` 校验）。中文及含空格路径在删除源包、断网且无 Forge/LLM 环境的冷根目录中可独立加载执行。

## 3. 原子发布与故障恢复

- 所有产物先在输出父目录下的临时 `.stage-*` 目录构建与校验，仅当生成、编译与清扫中间文件全部成功后才原子切换至 `output_root`。
- SDK 不匹配、权限拒绝、工具链缺失（如缺失 `ac_text_runtime.lib` 或 `rustc`）、源码编译失败、模拟发布故障或待创作入口阻塞时，均不会覆盖或破坏既有可运行的 `last-good` 产物。

## 4. 阶段收据与未交项边界

- `AcOutputReceipt`（`FORGE-AC-OUTPUT/1`）可在 A2R 尚处于 `NotRun` 时独立签发与验证。
- `ThreeBackendReceipt`（`FORGE-OUTPUTS-3/1`）要求 **AV、AC、A2R 三端均已独立通过**（禁止提前签发，且要求四项标准工程在同一源哈希集合上各自完成独立业务 oracle）。
- **明确未包含范围**：Linux / Web / Mobile 产物后端及 3D 原生（AC/A2R）产物尚未实现，保持 `NOT_RUN`。
