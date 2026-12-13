# Standalone Product Bundler (`SD-BUNDLE-01`)

Status: **Superseded by [windowed-standalone-player.md](windowed-standalone-player.md)** (`PLAN-019`; originally delivered in [PLAN-012](../plans/archive/012-standalone-distributable-exe-bundler.md)).

## 1. `crates/forge-player` Dependency Isolation

`crates/forge-player` (`[[bin]] name = "forge-player"`) depends strictly on neutral native/graphics runtime crates (`ace-core`, `ace-av`, `ace-av-core`, `ace-native`, `autographics-auto-driver`, `libloading`, `serde`, `serde_json`, `sha2`, `thiserror`) and contains **zero** dependencies on `forge-project`, `forge-runtime`, `forge-agent`, `forge-app`, `forge-outputs`, `forge-studio`, or `ureq`.

At launch (`forge-player.exe [--smoke] [--report <json>] [--bundle-dir <dir>]`), the executable:
1. Resolves its bundle directory from `--bundle-dir` or `std::env::current_exe()?.parent()`.
2. Loads `bundle-manifest.json` (`forge.standalone-bundle/1`) or `output-manifest.json`, rejecting `OutputBackend::Av` or `uses_av_fallback == true`.
3. Executes cold `WidgetApp` (`ac-widget-index.json` / `a2r-widget-index.json` + digest-checked DLL) or `Topdown2d` (`AcAssetModule` / `A2rAssetModule` + `NeutralGfxHost`), recording `asset_licenses`, live texts, tick world coords, and `passed: true`.

## 2. `forge.standalone-bundle/1` Packaging (`crates/forge-outputs/src/bundle.rs`)

- `build_standalone_bundle(&StandaloneBundleRequest)`:
  - Validates safe executable name & existing `player_exe_path` (`GateError::MissingTool` otherwise).
  - Stages AC/A2R outputs via `build_ac_output` / `build_a2r_output` (enforcing `UnboundCreationSlot` pre-export gate), copies `forge-player.exe` as `<product_name>.exe`, writes `bundle-manifest.json`, and enforces `assert_clean_bundle_tree` (zero `.rs`, `.forge`, `memory.json`, API credential markers, or widget `.at` files).
  - Atomically publishes `bundle_root`, preserving the previous working bundle on any fault or gate rejection.
