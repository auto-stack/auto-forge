# AutoForge V2 · Prompt-to-Prototype（`docs/specs/prompt-to-prototype.md`）

2026-12-13 · 由 [PLAN-005](../plans/archive/005-prompt-to-prototype.md) 实证交付（AV 桌面范围，Windows `x86_64-pc-windows-msvc`）。

## 1. 三类原型入口与新建页（`apps/forge/src/front/app.at`、`forge-app/src/prototype.rs`）

- **`PrototypeKind`**：支持 `App`（默认交互笔记原型）、`Game2D`（2D 游戏首页，含绑定 `scene.first` 创建槽位的「进入游戏」入口）、`Game3D`（3D 游戏首页，含绑定 `scene.first` 创建槽位的「进入游戏」入口）。
- **`TemplateRegistry`**：内置模板须声明允许列表内的开源许可（`MIT` / `Apache-2.0` / `BSD-2-Clause` / `BSD-3-Clause`），附带内容 SHA-256 摘要，并通过 `LanguagePort::verify_project` 编译门禁后方可使用；缺许可或哈希失配直接拒绝，且真实模板字节与哈希在创建完成后保持不变。
- **`apps/forge/src/front/app.at`**：在 Studio Shell 内集成三类入口按钮、Prompt 草稿框、创建/取消与最近工程状态，经 ACE `ComponentEventSessionProgram` 实编译验证。

## 2. 授权目标校验、模型预算与首帧计时（`PrototypeCoordinator`）

- **`CreationRequest` 与双次目标校验**：`submit_prototype`（调用模型前）与 `accept_prototype`（原子 staging 落盘前）两次校验 `target_root` 位于 `authorized_workspace_root` 内且不存在任何外部文件或 symlink/reparse 逃逸，同时拒绝空白 Prompt 与运行中占用目标。
- **隔离生成与真实变更**：模型仅读取基线模板授权源码（`TargetScope::EmptyBaseline`），仍受 `ProposalPolicy`（`16` 文件、`256 KiB`）约束；须产生可观察差异并通过 `LanguagePort` + 隔离 `PreviewSession` 方可进入试用。
- **`PrototypeMetrics`**：记录设备、模型、网络方式、缓存状态、模型/编译耗时与首个真实可交互帧耗时（`first_interactive_ms`），禁止把加载动画计入可交互帧。

## 3. 首次接受、取消、迟到结果与失败隔离

- **普通工程输出**：`accept_prototype` 经工作区 staging 目录原子切换至目标根并关闭候选预览，再用 `ForgeAppSession::open` 与 `reopen_ordinary_project` 打开，产物为普通 Node 源工程，无私密运行态依赖。
- **游戏首页边界**：006 接管前点击「进入游戏」通过 AV 派发 `EnterGame` 并输出带 `project_id` 与 `PrototypeKind` 的 `GameEntryEvent` 及能力等待状态，不伪造未生成场景。
- **取消与故障恢复**：生成中取消及取消后迟到模型响应立即丢弃且不创建目标目录，回收预览与 `OwnerRegistry` 句柄，保留草稿；发布写故障（`PublishFault`）清除半成品与 staging 目录且不写入 `RecentProjectsStore`，确保重试只发布一次。
